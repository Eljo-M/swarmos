// SPDX-License-Identifier: MIT
//! Only launch copies of this test binary as noninteractive fixtures.
use super::*;
use std::{io::Read, os::windows::io::AsHandle};
use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};

const FIXTURE: &str = "SWARM_TEST_WORKER_FIXTURE";

#[test]
fn quiet_child() {
    let Ok(mode) = std::env::var(FIXTURE) else {
        return;
    };
    if mode == "parent" || mode == "restricted" {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "windows::worker::tests::quiet_child",
            "--nocapture",
        ])
        .env(
            FIXTURE,
            if mode == "parent" {
                "hold"
            } else {
                "unexpected"
            },
        )
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
        if mode == "parent" {
            // Deliberately let the direct worker exit. The job still owns the
            // short-lived child, which publishes its own marker to this pipe.
            let descendant = cmd.stdout(Stdio::inherit()).spawn().unwrap();
            drop(descendant);
        } else {
            // Windows can reject creation or terminate a disallowed process
            // before user code runs. Both must prevent the sentinel.
            if let Ok(output) = cmd.output() {
                assert!(!output.status.success());
                assert!(!String::from_utf8_lossy(&output.stdout).contains("unexpected-child-ran"));
            }
            println!("process-limit-confirmed");
        }
    } else if mode == "unexpected" {
        println!("unexpected-child-ran");
    } else if mode == "echo" {
        let mut input = Vec::new();
        io::stdin().take(300_000).read_to_end(&mut input).unwrap();
        assert_eq!(input, vec![b'x'; 256 * 1024]);
        println!("worker-echo-confirmed");
    } else {
        assert_eq!(mode, "hold");
        println!("worker-holding");
        io::stdout().flush().unwrap();
        thread::sleep(Duration::from_secs(8));
    }
}

fn fixture(mode: &str, workers: usize) -> (Worker, ChildStdin, ChildStdout) {
    let path = std::env::current_exe().unwrap();
    let mut cmd = Command::new(&path);
    cmd.args([
        "--exact",
        "windows::worker::tests::quiet_child",
        "--nocapture",
    ])
    .env(FIXTURE, mode);
    Worker::suspend(&mut cmd, workers, File::open(&path).unwrap()).unwrap()
}

fn await_marker(output: ChildStdout, marker: &'static str) {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut data = Vec::new();
        for byte in io::BufReader::new(output).bytes().take(4096) {
            let Ok(byte) = byte else { break };
            data.push(byte);
            if data.ends_with(marker.as_bytes()) {
                let _ = tx.send(true);
                return;
            }
        }
    });
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(true));
}

#[test]
fn reaps_descendants_after_leader_exit_even_with_another_job_handle() {
    let (mut worker, _, output) = fixture("parent", 1);
    let count = worker.job.as_ref().unwrap().retained_probe();
    worker.resume(&AtomicBool::new(false)).unwrap();
    await_marker(output, "worker-holding");
    assert_eq!(
        unsafe { WaitForSingleObject(worker.child.as_raw_handle(), 2500) },
        WAIT_OBJECT_0
    );
    // The descendant sent the marker. Count can include a console host in
    // addition to the fixture. The important transition is to an empty job.
    assert!(count().is_some_and(|n| n > 0));
    worker.shutdown();
    let start = std::time::Instant::now();
    while count() != Some(0) && start.elapsed() < Duration::from_secs(1) {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(count(), Some(0));
}
#[test]
fn inference_and_probe_jobs_block_descendants_before_user_code() {
    for job in [
        Job::probe().unwrap(),
        Job::model(491400032, false, false, 60).unwrap(),
    ] {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "windows::worker::tests::quiet_child",
            "--nocapture",
        ])
        .env(FIXTURE, "restricted")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        let mut worker = Worker::start_suspended(&mut cmd, job).unwrap();
        let output = worker.take_stdout().unwrap();
        worker.resume(&AtomicBool::new(false)).unwrap();
        await_marker(output, "process-limit-confirmed");
    }
}
#[test]
fn cancellation_preserves_suspension_and_reaps_only_that_worker() {
    let (mut first, _, _) = fixture("hold", 2);
    let (mut second, _, output) = fixture("hold", 2);
    let handle = first.child.as_handle().try_clone_to_owned().unwrap();
    assert!(first.job.as_ref().unwrap().verify(&second.child).is_err());
    assert!(first.resume(&AtomicBool::new(true)).is_err());
    assert!(!first.started);
    assert_eq!(
        unsafe { WaitForSingleObject(handle.as_raw_handle(), 40) },
        WAIT_TIMEOUT
    );
    drop(first);
    assert_eq!(
        unsafe { WaitForSingleObject(handle.as_raw_handle(), 2000) },
        WAIT_OBJECT_0
    );
    second.resume(&AtomicBool::new(false)).unwrap();
    await_marker(output, "worker-holding");
    assert!(second.try_wait().unwrap().is_none());
    assert!(second.resume(&AtomicBool::new(false)).is_err());
    let handle = second.child.as_handle().try_clone_to_owned().unwrap();
    drop(second);
    assert_eq!(
        unsafe { WaitForSingleObject(handle.as_raw_handle(), 2000) },
        WAIT_OBJECT_0
    );
}

#[test]
fn real_jobs_for_batch_sizes_one_through_four() {
    assert!(Job::split(0).is_err());
    assert!(Job::split(5).is_err());
    for count in 1..=4 {
        let (worker, _, _) = fixture("hold", count);
        worker.job.as_ref().unwrap().verify(&worker.child).unwrap();
    }
}

#[test]
fn startup_orders_limits_and_io_before_the_first_instruction() {
    let (mut worker, writer, output) = fixture("echo", 1);
    let transfer = Transfer::begin(writer, "x".repeat(256 * 1024)).unwrap();
    assert_eq!(
        transfer.0.recv_timeout(Duration::from_millis(100)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    worker.resume(&AtomicBool::new(false)).unwrap();
    await_marker(output, "worker-echo-confirmed");
    transfer.verify().unwrap();
}

#[test]
fn an_inherited_compatible_job_remains_in_effect() {
    let (mut worker, _, _) = fixture("hold", 1);
    let inner = Job::new().unwrap();
    inner.bind(&mut worker.child).unwrap();
    worker.job.as_ref().unwrap().verify(&worker.child).unwrap();
    inner.verify(&worker.child).unwrap();
    drop(inner);
    assert_eq!(
        unsafe { WaitForSingleObject(worker.child.as_raw_handle(), 2000) },
        WAIT_OBJECT_0
    );
}

#[test]
fn stalled_input_cannot_keep_a_cancelled_worker_alive() {
    let (worker, writer, _) = fixture("hold", 1);
    let transfer = Transfer::begin(writer, "x".repeat(256 * 1024)).unwrap();
    drop(worker);
    assert!(transfer.verify().is_err());
}

#[test]
fn model_and_probe_profiles_can_run_noninteractive_fixtures() {
    // No model or GPU driver is loaded here. Exercise the real suspended
    // launch path and all three handles, using only the test executable.
    for job in [
        Job::model(491400032, false, false, 10).unwrap(),
        Job::model(2740937888, true, true, 90).unwrap(),
        Job::probe().unwrap(),
    ] {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "windows::worker::tests::quiet_child",
            "--nocapture",
        ])
        .env(FIXTURE, "hold")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        let mut worker = Worker::start_suspended(&mut cmd, job).unwrap();
        assert!(worker.take_stdin().is_err());
        let output = worker.take_stdout().unwrap();
        let _diagnostics = worker.take_stderr().unwrap();
        worker.resume(&AtomicBool::new(false)).unwrap();
        await_marker(output, "worker-holding");
        worker.shutdown();
        worker.shutdown();
        assert!(worker.try_wait().unwrap().is_some());
    }
}

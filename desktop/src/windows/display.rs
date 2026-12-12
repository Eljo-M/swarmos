// SPDX-License-Identifier: MIT
//! Bind a host operation to the approved work area in physical screen coordinates.
use super::{executable, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::Read,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Display {
    // Keep this field order in sync with DisplayTarget.Json in Actions.cs.
    pub id: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    primary: bool,
    dpi: u32,
}
impl Display {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}
fn validate(list: &[Display]) -> Result<()> {
    let mut ids = HashSet::new();
    if !(1..=32).contains(&list.len()) || list.iter().filter(|d| d.primary).count() != 1 {
        return Err("Windows display list is incomplete.".into());
    }
    for d in list {
        let suffix = d.id.strip_prefix(r"\\.\DISPLAY").unwrap_or_default();
        if !(1..=10).contains(&suffix.len())
            || !suffix.bytes().all(|b| b.is_ascii_digit())
            || !ids.insert(&d.id)
            || !(72..=480).contains(&d.dpi)
            || ![d.width, d.height].iter().all(|n| (1..=65535).contains(n))
            || ![d.x, d.y]
                .iter()
                .all(|n| (-1_000_000..=1_000_000).contains(n))
            || d.x + d.width > 1_000_000
            || d.y + d.height > 1_000_000
        {
            return Err("Invalid Windows display details.".into());
        }
    }
    Ok(())
}
pub(super) fn validate_one(display: &Display) -> Result<()> {
    // A recorded work area may have been a secondary monitor.
    validate(&[Display {
        primary: true,
        ..display.clone()
    }])
}
pub fn select(list: &[Display], requested: Option<&Display>) -> Result<Display> {
    validate(list)?;
    match requested {
        Some(d) if list.contains(d) => Ok(d.clone()),
        Some(_) => Err("Display changed. Refresh and choose the display again.".into()),
        None if list.len() == 1 => Ok(list[0].clone()),
        None => Err("Select one display before approving Windows actions.".into()),
    }
}

/// Discovery invokes the same hash-pinned, unelevated companion as execution.
/// Bound both its output and its lifetime if the desktop becomes inaccessible.
pub fn inventory() -> Result<Vec<Display>> {
    const LIMIT: u64 = 16 * 1024;
    let mut child = Command::new(executable()?)
        .arg("displays")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Windows display inventory unavailable.")?;
    drop(child.stdin.take());
    let mut input = child.stdout.take().unwrap().take(LIMIT + 1);
    let reader = thread::spawn(move || {
        let mut v = Vec::new();
        input.read_to_end(&mut v).map(|_| v)
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => break,
            Ok(Some(_)) => {
                return Err("Could not inspect displays. Run SwarmOS without elevation.".into())
            }
            Ok(None) if started.elapsed() < Duration::from_secs(5) => {
                thread::sleep(Duration::from_millis(12))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Windows display discovery interrupted.".into());
            }
        }
    }
    let output = reader
        .join()
        .ok()
        .and_then(|r| r.ok())
        .filter(|v| v.len() <= LIMIT as usize)
        .ok_or("Unreadable Windows display list.")?;
    let list: Vec<Display> =
        serde_json::from_slice(&output).map_err(|_| "Invalid Windows display response.")?;
    validate(&list)?;
    Ok(list)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn display(primary: bool) -> Display {
        Display {
            id: format!(r"\\.\DISPLAY{}", if primary { 1 } else { 2 }),
            x: if primary { 0 } else { -1920 },
            y: 0,
            width: 1920,
            height: 1040,
            primary,
            dpi: if primary { 144 } else { 96 },
        }
    }
    #[test]
    fn placement_requires_current_geometry_and_a_single_target() {
        let main = display(true);
        let side = display(false);
        let both = [main.clone(), side.clone()];
        assert_eq!(select(&both[..1], None).unwrap(), main);
        assert!(select(&both, None).is_err());
        assert_eq!(select(&both, Some(&side)).unwrap(), side);
        assert!(select(&both[..1], Some(&side)).is_err());
        assert!(side.contains(-1920, 0) && side.contains(-1, 1039));
        assert!(!side.contains(0, 0) && !side.contains(-1920, 1040));
        for changed in [
            Display {
                x: 0,
                ..side.clone()
            },
            Display {
                height: 1024,
                ..side.clone()
            },
            Display {
                dpi: 120,
                ..side.clone()
            },
            Display {
                primary: true,
                ..side.clone()
            },
        ] {
            assert!(select(&both, Some(&changed)).is_err());
        }
        assert_eq!(
            serde_json::to_string(&side).unwrap(),
            r#"{"id":"\\\\.\\DISPLAY2","x":-1920,"y":0,"width":1920,"height":1040,"primary":false,"dpi":96}"#
        );
    }
    #[test]
    fn rejects_ambiguous_or_untrusted_layouts() {
        assert!(validate(&[]).is_err());
        assert!(validate(&[display(false)]).is_err());
        assert!(validate(&[display(true), display(true)]).is_err());
        for invalid in [
            Display {
                id: "\\\\.\\DISPLAY1\n".into(),
                ..display(false)
            },
            Display {
                id: r"\\.\DISPLAY1".into(),
                ..display(false)
            },
            Display {
                width: 0,
                ..display(false)
            },
            Display {
                x: i32::MAX,
                ..display(false)
            },
            Display {
                dpi: 0,
                ..display(false)
            },
        ] {
            assert!(validate(&[display(true), invalid]).is_err())
        }
    }
}

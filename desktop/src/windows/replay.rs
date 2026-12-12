// SPDX-License-Identifier: MIT
//! Host-observed operation targets, not a screen recording. No draft text or input is stored.
use super::{display, Display};
use crate::{audit::directory, proof::*};
use serde::{Deserialize, Serialize};
use std::{fs, io::Read, path::Path};

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub slot: usize,
    pub role: String,
    pub action: String,
    pub x: i32,
    pub y: i32,
    pub elapsed_ms: u64,
    pub readback_hash: String,
}
impl Sample {
    pub fn commitment(&self, mode: &str, display: &Display) -> Result<String> {
        Ok(hash(bytes(&(
            "swarmos.windows.event.v1",
            mode,
            display,
            self,
        ))?))
    }
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    pub version: u8,
    pub mode: String,
    pub display: Display,
    pub events: Vec<Sample>,
}

impl Replay {
    pub fn verify(&self, chain: &[Body]) -> Result<()> {
        let fail = || "Recorded Windows actions do not match the signed run.".to_string();
        let head = chain.first().ok_or_else(fail)?;
        if self.version != 1
            || !matches!(
                self.mode.as_str(),
                "calculator" | "project" | "notes" | "work"
            )
            || self.events.is_empty()
            || chain.len() != self.events.len() + 1
            || head.tool_invocations != ["host.start"]
            || head.status != "prepared"
            || head.plan_hash != head.pre_state_hash
            || head.plan_hash != head.post_state_hash
            || head.rollback_pointer != "none"
        {
            return Err(fail());
        }
        display::validate_one(&self.display)?;
        let mut prev = &head.post_state_hash;
        let mut time = 0;
        let mut finished = [false; 4];
        let mut started = [false; 4];
        for (e, row) in self.events.iter().zip(&chain[1..]) {
            let saved = matches!(e.action.as_str(), "save" | "equalButton");
            if e.slot >= 4
                || finished[e.slot]
                || e.elapsed_ms < time
                || e.elapsed_ms > 46_000
                || !self.display.contains(e.x, e.y)
                || e.readback_hash.len() != 64
                || !e
                    .readback_hash
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                || e.role.is_empty()
                || !e.role.bytes().all(|c| c.is_ascii_alphabetic())
                || !e.action.bytes().all(|c| c.is_ascii_alphanumeric())
                || row.plan_hash != head.plan_hash
                || row.policy_proof != head.policy_proof
                || row.rollback_pointer != "none"
                || &row.pre_state_hash != prev
                || row.status != if saved { "verified" } else { "observed" }
                || row.tool_invocations != [format!("windows.{}.{}.{}", e.slot, e.role, e.action)]
                || e.commitment(&self.mode, &self.display)? != row.post_state_hash
                || (e.action == "open") == started[e.slot]
            {
                return Err(fail());
            }
            started[e.slot] = true;
            finished[e.slot] = saved;
            time = e.elapsed_ms;
            prev = &row.post_state_hash;
        }
        if finished != started || !finished[0] || (self.mode == "project" && !finished[1]) {
            return Err(fail());
        }
        Ok(())
    }
}

fn read(file: &Path, limit: u64) -> Result<Vec<u8>> {
    if fs::symlink_metadata(file)
        .map_err(|_| "Windows history unavailable.")?
        .file_type()
        .is_file()
    {
        let mut v = Vec::new();
        fs::File::open(file)
            .and_then(|f| f.take(limit + 1).read_to_end(&mut v))
            .map_err(|_| "Windows history unavailable.")?;
        if v.len() <= limit as usize {
            return Ok(v);
        }
    }
    Err("Invalid Windows history.".into())
}
pub fn load(path: &Path, anchor: &Anchor) -> Result<Replay> {
    directory(path)?;
    let records = verify(
        &read(&path.join("receipts.jsonl"), 4 * 1024 * 1024)?,
        anchor,
    )?;
    let data: Replay = serde_json::from_slice(&read(&path.join("desktop.json"), 512 * 1024)?)
        .map_err(|_| "Invalid Windows timeline.")?;
    data.verify(&records)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn any_changed_coordinate_timing_or_output_invalidates_playback() {
        let display:Display=serde_json::from_str(r#"{"id":"\\\\.\\DISPLAY2","x":-1920,"y":0,"width":1920,"height":1040,"primary":false,"dpi":96}"#).unwrap();
        let mut run = Replay {
            version: 1,
            mode: "notes".into(),
            display,
            events: vec![],
        };
        let temp = std::env::temp_dir().join(crate::audit::token());
        fs::create_dir(&temp).unwrap();
        let id = crate::audit::token();
        let mut c = Chain::new(
            &temp.join("receipts.jsonl"),
            &id,
            &hash("nonce"),
            ed25519_dalek::SigningKey::generate(&mut rand::rngs::OsRng),
        )
        .unwrap();
        let plan = hash("plan");
        let mut prev = plan.clone();
        c.record(
            &plan,
            &hash("policy"),
            &prev,
            &prev,
            "host.start",
            "prepared",
            "none",
        )
        .unwrap();
        for (n, act) in ["open", "insert", "save"].iter().enumerate() {
            let e = Sample {
                slot: 0,
                role: "Writer".into(),
                action: act.to_string(),
                x: -17,
                y: 110,
                elapsed_ms: 100 * n as u64,
                readback_hash: hash(if n == 0 { "" } else { "one" }),
            };
            let next = e.commitment("notes", &run.display).unwrap();
            c.record(
                &plan,
                &hash("policy"),
                &prev,
                &next,
                &format!("windows.0.Writer.{act}"),
                if n == 2 { "verified" } else { "observed" },
                "none",
            )
            .unwrap();
            run.events.push(e);
            prev = next;
        }
        let path = temp.join("desktop.json");
        create(&path, &bytes(&run).unwrap()).unwrap();
        assert!(load(&temp, &c.anchor).is_ok());
        let chain = verify(&fs::read(temp.join("receipts.jsonl")).unwrap(), &c.anchor).unwrap();
        for n in 0..8 {
            let mut edited = run.clone();
            match n {
                0 => edited.events[1].elapsed_ms += 1,
                1 => edited.events[1].x += 1,
                2 => edited.events[1].readback_hash = hash("different"),
                3 => edited.events[0].role = "Editor".into(),
                4 => edited.mode = "calculator".into(),
                5 => edited.events[1].slot = 1,
                6 => edited.events.swap(0, 1),
                _ => {
                    edited.events.pop();
                }
            }
            assert!(edited.verify(&chain).is_err());
        }
    }
}

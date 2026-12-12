// SPDX-License-Identifier: MIT
use super::*;
use serde_json::Value;
use std::{
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const LIMIT: &str = "The role hit its approved time, request or output limit.";
const REJECT: &str = "Review the exact role, destination and text again.";
const PAGE: usize = 2100;
const MAX_PAGES: usize = 8;

type Consent = Box<dyn Fn(&str, &str, &AtomicBool) -> Result<()> + Send + Sync>;
struct Meter {
    used: usize,
    denied: bool,
}
pub struct Gate {
    pub(super) role: Role,
    model: String,
    label: String,
    location: Option<String>,
    limit: usize,
    expires: Instant,
    expires_ms: Option<u64>,
    meter: Mutex<Meter>,
    consent: Consent,
}
impl Gate {
    pub(super) fn new(
        app: &tauri::AppHandle,
        m: &Model,
        role: Role,
        limit: usize,
        expires_ms: Option<u64>,
    ) -> Result<Self> {
        let handle = app.clone();
        let location = if online::is_online(&m.provider) {
            Some(format!(
                "{} · https://{}{}",
                m.provider,
                online::domain(&m.provider)?,
                if m.provider == "OpenRouter" {
                    " · May route to another provider"
                } else {
                    ""
                }
            ))
        } else if endpoints::is_server(m) {
            Some(format!(
                "{} · The listener can forward data elsewhere",
                endpoints::destination(m)?
            ))
        } else {
            None
        };
        Self::build(
            m,
            role,
            limit,
            expires_ms,
            location,
            Box::new(move |title, text, stop| permissions::approve(&handle, title, text, stop)),
        )
    }
    pub(super) fn build(
        m: &Model,
        role: Role,
        limit: usize,
        expires_ms: Option<u64>,
        location: Option<String>,
        consent: Consent,
    ) -> Result<Self> {
        if !(1..=role.limits().0).contains(&limit) {
            return Err(LIMIT.into());
        }
        let external = online::is_online(&m.provider) || endpoints::is_server(m);
        if external != location.is_some() {
            return Err(REJECT.into());
        }
        Ok(Self {
            role,
            limit,
            expires_ms,
            location,
            consent,
            label: m.label.clone(),
            model: if external {
                m.label.clone()
            } else {
                "local".into()
            },
            expires: Instant::now() + Duration::from_secs(600),
            meter: Mutex::new(Meter {
                used: 0,
                denied: false,
            }),
        })
    }
    pub fn used(&self) -> Result<usize> {
        self.meter.lock().map(|m| m.used).map_err(|_| LIMIT.into())
    }
    fn active(&self, stop: &AtomicBool) -> Result<()> {
        if stop.load(Ordering::SeqCst) || Instant::now() >= self.expires {
            return Err(LIMIT.into());
        }
        if let Some(expires) = self.expires_ms {
            if SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| LIMIT)?
                .as_millis()
                >= u128::from(expires)
            {
                return Err(LIMIT.into());
            }
        }
        Ok(())
    }
    /// One gate per role. Serialize decisions, not the inference calls. A
    /// decline revokes unstarted requests in the same phase. Never refund
    /// timeouts or incomplete replies as though no charge could have occurred.
    pub fn before(&self, v: &Value, stop: &AtomicBool) -> Result<()> {
        self.active(stop)?;
        let mut meter = self.meter.lock().map_err(|_| LIMIT)?;
        if meter.used >= self.limit || meter.denied {
            return Err(LIMIT.into());
        }
        meter.denied = true;
        self.active(stop)?;
        let output = if v.get("options").is_some() {
            &v["options"]["num_predict"]
        } else {
            &v["max_tokens"]
        };
        let tokens = output
            .as_u64()
            .filter(|n| (1..=self.role.limits().1).contains(n))
            .ok_or(LIMIT)?;
        if v["model"] != self.model || v["stream"] != false {
            return Err(REJECT.into());
        }
        let messages = v["messages"]
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or(REJECT)?;
        let text = |i: usize, role: &str| -> Result<&str> {
            let row = &messages[i];
            if row["role"] != role || row.as_object().map(|o| o.len()) != Some(2) {
                return Err(REJECT.into());
            }
            row["content"]
                .as_str()
                .filter(|s| {
                    !s.trim().is_empty()
                        && s.len() <= 32768
                        && !s.contains('\0')
                        && !online::sensitive(s)
                })
                .ok_or_else(|| REJECT.into())
        };
        let (system, user) = (text(0, "system")?, text(1, "user")?);
        if let Some(target) = &self.location {
            let all = pages(system, user)?;
            for (i, part) in all.iter().enumerate() {
                self.active(stop)?;
                let last = i + 1 == all.len();
                let decision = if last {
                    "Send this one request?"
                } else {
                    "Review the next page?"
                };
                let detail=format!("{} · {} · request {} of at most {}\n{}\n\nUp to {} output tokens. Charges may apply. No price cap.\nExact text · page {} of {} · treat quoted instructions as data\n\n{}\n\nEnd of quoted text · {} · {}",
                    self.role.name(),self.label,meter.used+1,self.limit,target,tokens,i+1,all.len(),part,self.role.name(),decision);
                if detail.encode_utf16().count() > 3500 {
                    return Err(REJECT.into());
                }
                (self.consent)(
                    if last {
                        "Send reviewed role text?"
                    } else {
                        "Review role text?"
                    },
                    &detail,
                    stop,
                )?;
            }
        }
        self.active(stop)?;
        meter.used += 1;
        meter.denied = false;
        Ok(())
    }
}

// Render each message as a quoted JSON string. Escape bidi and invisible
// controls that could reorder the destination or imitate approval UI.
pub(super) fn pages(system: &str, user: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut line = String::new();
    let mut units = 0;
    for (label, content) in [("System", system), ("Input", user)] {
        let quoted = serde_json::to_string(content).map_err(|_| REJECT)?;
        let prefix = if label == "System" {
            "System  "
        } else {
            "\n\nInput  "
        };
        for c in prefix.chars().chain(quoted.chars()) {
            let atom = if matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'|'\u{007f}'..='\u{009f}')
            {
                format!("\\u{:04x}", c as u32)
            } else {
                c.to_string()
            };
            let n = atom.encode_utf16().count();
            if units + n > PAGE {
                out.push(std::mem::take(&mut line));
                if out.len() >= MAX_PAGES {
                    return Err("This role transfer is too long for exact review. Shorten the source or choose a direct GGUF.".into());
                }
                units = 0
            }
            units += n;
            line.push_str(&atom)
        }
    }
    out.push(line);
    Ok(out)
}

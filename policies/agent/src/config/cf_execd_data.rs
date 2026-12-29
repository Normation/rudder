use anyhow::{Context, Result, bail};
use chrono::{DateTime, Local, NaiveTime, TimeDelta};
use std::num::NonZeroU64;
use std::str::FromStr;

/// jenkins hash <https://en.wikipedia.org/wiki/Jenkins_hash_function#one-at-a-time>
fn hash(s: &[u8]) -> u32 {
    let mut h: u32 = 0;
    for &c in s {
        h = h.wrapping_add(c as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// Inventory next run can be uncomputable when timezone switch are occurring
#[derive(Default)]
pub struct NextRun {
    pub agent: Option<DateTime<Local>>,
    pub inventory: Option<DateTime<Local>>,
}

/// Data written by cf-execd in /var/rudder/tmp/cf-execd.data
pub struct CFExecdData {
    hash_input: String,
    startup_time: u64,
    splay_minutes: u64,
    run_period_minutes: NonZeroU64,
    inventory_splay_hash: u64,
}

impl CFExecdData {
    pub fn next_runs(&self, now: DateTime<Local>) -> Result<NextRun> {
        let timestamp = u64::try_from(now.timestamp())?;
        let period_seconds = self.run_period_minutes.get() * 60;
        let h = u64::from(hash(self.hash_input.as_bytes()));
        let splay_seconds = self.splay_minutes * 60 * h / u64::from(u32::MAX);
        let last_wake_up = timestamp - (timestamp % period_seconds) + (self.startup_time % 60);
        let mut run_time = last_wake_up + splay_seconds;
        if run_time < timestamp {
            run_time += period_seconds;
        }

        let wait = i64::try_from(run_time - timestamp)?;

        let inventory_id = self.inventory_splay_hash * 21600 / (period_seconds * 268435455);
        let inventory_runtime = i64::try_from(
            inventory_id * period_seconds + (self.startup_time % 60) + splay_seconds,
        )?;

        Ok(NextRun {
            agent: Some(now + TimeDelta::seconds(wait)),
            inventory: now
                .date_naive()
                .and_time(NaiveTime::MIN)
                .and_local_timezone(Local)
                .earliest()
                .map(|midnight| midnight + TimeDelta::seconds(inventory_runtime)),
        })
    }
}

impl FromStr for CFExecdData {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        let mut l = s.lines();
        let mut next = |what: &str| {
            l.next()
                .map(str::trim)
                .with_context(|| format!("missing {what}"))
        };
        let hash_input = next("hash input")?.to_owned();
        let startup_time = u64::from_str(next("startup time")?)?;
        let splay_minutes = next("splay")?.parse()?;
        let run_period_minutes = NonZeroU64::from_str(next("run period")?)?;
        let inventory_splay_hash = u64::from_str_radix(next("inventory hash")?, 16)?;

        if run_period_minutes.get() > 1440 {
            bail!("run period {run_period_minutes} mn is longer than a day");
        }
        if splay_minutes > run_period_minutes.get() {
            bail!("splay {splay_minutes} mn is longer than the run period");
        }
        if inventory_splay_hash > 0xFFF_FFFF {
            bail!("inventory splay hash {inventory_splay_hash:x} exceeds 28 bits");
        }

        Ok(Self {
            hash_input,
            startup_time,
            splay_minutes,
            run_period_minutes,
            inventory_splay_hash,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("a", 3392050242)]
    #[case("The quick brown fox jumps over the lazy dog", 1369346549)]
    fn jenkins_one_at_a_time(#[case] input: &str, #[case] expected: u32) {
        assert_eq!(hash(input.as_bytes()), expected)
    }
}

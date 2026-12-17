use crate::{Error, Result};
use serde_json::Number;
use std::cmp::Reverse;

// Keep the decimal position and the significant digits. JSON times can
// straddle a closed boundary even when they round to the same double.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub enum Timestamp {
    Negative(Reverse<(i64, String)>),
    Zero,
    Positive((i64, String)),
}
impl Timestamp {
    pub fn new(value: &Number) -> Result<Self> {
        let raw = value.as_str();
        let unsigned = raw.strip_prefix('-').unwrap_or(raw);
        let (mantissa, e) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
        let exponent = e.parse::<i32>().map_err(|_| Error("timestamp"))?;
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let combined = format!("{whole}{fraction}");
        let significant = combined.trim_start_matches('0');
        if significant.is_empty() {
            return Ok(Self::Zero);
        }
        let position = i64::from(exponent) + significant.len() as i64 - fraction.len() as i64;
        let key = (position, significant.trim_end_matches('0').to_owned());
        Ok(if raw.starts_with('-') {
            Self::Negative(Reverse(key))
        } else {
            Self::Positive(key)
        })
    }

    pub fn exact(&self) -> String {
        let (sign, (position, digits)) = match self {
            Self::Negative(Reverse(key)) => ("-", key),
            Self::Zero => return "0".to_owned(),
            Self::Positive(key) => ("", key),
        };
        let scale = position - digits.len() as i64;
        if (0..=19).contains(&scale) {
            format!("{sign}{digits}{}", "0".repeat(scale as usize))
        } else if *position > 0 && scale < 0 {
            let (whole, fraction) = digits.split_at(*position as usize);
            format!("{sign}{whole}.{fraction}")
        } else {
            format!("{sign}{digits}e{scale}")
        }
    }
}

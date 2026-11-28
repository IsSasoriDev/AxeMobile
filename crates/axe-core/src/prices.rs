//! Live electricity prices for the price rule: Nord Pool day-ahead,
//! aWATTar (Germany, Austria) or Tibber. Spot prices come without taxes or
//! grid fees; Tibber's include them.

use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use serde_json::{json, Value};

use crate::db;
use crate::miner::Client;

#[derive(Debug, Clone, Serialize)]
pub struct Price {
    /// per kWh, in `currency`
    pub value: f64,
    pub currency: String,
    pub source: String,
    /// when this price period ends (unix)
    pub until: i64,
    pub fetched: i64,
}

fn rfc3339(s: &str) -> Option<i64> {
    // "2026-11-28T14:00:00Z" or with an offset like "+01:00"
    let s = s.trim();
    if s.len() < 19 {
        return None;
    }
    let (date, time) = (&s[..10], &s[11..19]);
    let mut d = date.split('-').map(|x| x.parse::<i64>());
    let (y, m, dd) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut t = time.split(':').map(|x| x.parse::<i64>());
    let (hh, mm, ss) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    // days from civil (Howard Hinnant)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + dd - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let mut ts = days * 86_400 + hh * 3600 + mm * 60 + ss;
    let rest = &s[19..];
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if let Some(sign) = rest.chars().next().filter(|c| *c == '+' || *c == '-') {
        let off = &rest[1..];
        let oh: i64 = off.get(0..2)?.parse().ok()?;
        let om: i64 = off.get(3..5).and_then(|x| x.parse().ok()).unwrap_or(0);
        let o = oh * 3600 + om * 60;
        ts -= if sign == '+' { o } else { -o };
    }
    Some(ts)
}

pub async fn fetch(client: &Client, source: &str, area: &str, token: &str) -> Result<Price> {
    let now = db::now();
    let http = client.http();
    match source {
        "nordpool" => {
            let area = if area.trim().is_empty() { "SE3".to_string() } else { area.trim().to_uppercase() };
            for d in [now, now - 86_400] {
                let date = crate::report::date(d.div_euclid(86_400));
                let v: Value = http
                    .get("https://dataportal-api.nordpoolgroup.com/api/DayAheadPrices")
                    .query(&[("date", date.as_str()), ("market", "DayAhead"), ("deliveryArea", area.as_str()), ("currency", "EUR")])
                    .send()
                    .await?
                    .json()
                    .await
                    .unwrap_or(Value::Null);
                for e in v.get("multiAreaEntries").and_then(|x| x.as_array()).into_iter().flatten() {
                    let (Some(a), Some(b)) = (
                        e.get("deliveryStart").and_then(|x| x.as_str()).and_then(rfc3339),
                        e.get("deliveryEnd").and_then(|x| x.as_str()).and_then(rfc3339),
                    ) else {
                        continue;
                    };
                    if a <= now && now < b {
                        let mwh = e.get("entryPerArea").and_then(|x| x.get(&area)).and_then(|x| x.as_f64()).ok_or_else(|| anyhow!("no price for {area}"))?;
                        return Ok(Price { value: mwh / 1000.0, currency: "€".into(), source: format!("Nord Pool {area}"), until: b, fetched: now });
                    }
                }
            }
            bail!("Nord Pool has no price for {area} right now")
        }
        "awattar" => {
            let host = if area.trim().eq_ignore_ascii_case("at") { "api.awattar.at" } else { "api.awattar.de" };
            let v: Value = http.get(format!("https://{host}/v1/marketdata")).send().await?.json().await?;
            for e in v.get("data").and_then(|x| x.as_array()).into_iter().flatten() {
                let a = e.get("start_timestamp").and_then(|x| x.as_i64()).unwrap_or(0) / 1000;
                let b = e.get("end_timestamp").and_then(|x| x.as_i64()).unwrap_or(0) / 1000;
                if a <= now && now < b {
                    let mwh = e.get("marketprice").and_then(|x| x.as_f64()).ok_or_else(|| anyhow!("no price"))?;
                    return Ok(Price { value: mwh / 1000.0, currency: "€".into(), source: "aWATTar".into(), until: b, fetched: now });
                }
            }
            bail!("aWATTar has no price for now")
        }
        "tibber" => {
            if token.trim().is_empty() {
                bail!("Tibber needs an API token");
            }
            let q = json!({"query": "{viewer{homes{currentSubscription{priceInfo{current{total currency startsAt}}}}}}"});
            let r = http.post("https://api.tibber.com/v1-beta/gql").bearer_auth(token.trim()).json(&q).send().await?;
            if !r.status().is_success() {
                bail!("Tibber said {}", r.status().as_u16());
            }
            let v: Value = r.json().await?;
            let cur = v
                .pointer("/data/viewer/homes/0/currentSubscription/priceInfo/current")
                .ok_or_else(|| anyhow!("Tibber sent no price"))?;
            let total = cur.get("total").and_then(|x| x.as_f64()).ok_or_else(|| anyhow!("Tibber sent no price"))?;
            let start = cur.get("startsAt").and_then(|x| x.as_str()).and_then(rfc3339).unwrap_or(now);
            Ok(Price {
                value: total,
                currency: cur.get("currency").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                source: "Tibber".into(),
                until: start + 3600,
                fetched: now,
            })
        }
        _ => bail!("no price source"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339("2024-01-01T00:00:00Z"), Some(1_704_067_200));
        assert_eq!(rfc3339("2024-01-01T01:00:00+01:00"), Some(1_704_067_200));
        assert_eq!(rfc3339("2024-01-01T00:00:00.000-02:00"), Some(1_704_074_400));
    }
}

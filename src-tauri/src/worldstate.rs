use serde_json::{json, Map, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TTL: Duration = Duration::from_secs(60);
type Payload = Map<String, Value>;

struct CachedWorldState {
    stored_at: Instant,
    response: Value,
}

#[derive(Default)]
pub struct WorldStateCache {
    latest: Mutex<Option<CachedWorldState>>,
}

impl WorldStateCache {
    fn get(&self, force: bool, now: Instant) -> Option<Value> {
        if force {
            return None;
        }
        let latest = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        let entry = latest.as_ref()?;
        if now.duration_since(entry.stored_at) >= TTL {
            return None;
        }
        let mut response = entry.response.clone();
        response["cached"] = Value::Bool(true);
        Some(response)
    }

    fn store(&self, response: &Value, stored_at: Instant) {
        let mut latest = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        *latest = Some(CachedWorldState {
            stored_at,
            response: response.clone(),
        });
    }
}

fn trim_warframestat_payload(mut stat: Payload) -> Payload {
    for key in [
        "news",
        "conclaveChallenges",
        "darkSectors",
        "persistentEnemies",
        "syndicateMissions",
        "flashSales",
        "simaris",
    ] {
        stat.remove(key);
    }
    stat
}

fn extract_de_conquests(de: &Payload) -> &[Value] {
    de.get("Conquests")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn extract_de_fallback(de: &Payload) -> Payload {
    ["VoidTraders", "LiteSorties", "Alerts", "Invasions"]
        .into_iter()
        .map(|key| (key.to_owned(), de.get(key).cloned().unwrap_or(Value::Null)))
        .collect()
}

async fn fetch(request: reqwest::RequestBuilder) -> Result<Payload, String> {
    let response = request
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?;
    response.json::<Payload>().await.map_err(|e| e.to_string())
}

fn combine(stat: Result<Payload, String>, de: Result<Payload, String>) -> Result<Value, String> {
    let mut errors = Vec::new();
    let stat = stat
        .map(trim_warframestat_payload)
        .map_err(|e| errors.push(format!("warframestat: {e}")))
        .ok();
    let de = de.map_err(|e| errors.push(format!("de: {e}"))).ok();
    let source = match (&stat, &de) {
        (Some(_), Some(_)) => "warframestat+de",
        (Some(_), None) => "warframestat",
        (None, Some(_)) => "de",
        (None, None) => return Err(errors.join("; ")),
    };
    let conquests = de.as_ref().map(extract_de_conquests).unwrap_or_default();
    let fallback = de
        .as_ref()
        .filter(|_| stat.is_none())
        .map(extract_de_fallback);
    let fetched_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    Ok(json!({
        "fetchedAtMs": fetched_at_ms,
        "cached": false,
        "source": source,
        "stat": stat,
        "conquests": conquests,
        "deFallback": fallback,
        "errors": errors,
    }))
}

#[tauri::command]
pub async fn worldstate_fetch(
    force: Option<bool>,
    state: tauri::State<'_, WorldStateCache>,
) -> Result<Value, String> {
    if let Some(hit) = state.get(force.unwrap_or_default(), Instant::now()) {
        return Ok(hit);
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(concat!("TennoBuildVault/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let de = tauri::async_runtime::spawn(fetch(
        client
            .get("https://api.warframe.com/cdn/worldState.php")
            .timeout(Duration::from_secs(10)),
    ));
    let stat = fetch(client.get("https://api.warframestat.us/pc/")).await;
    let de = de.await.unwrap_or_else(|e| Err(e.to_string()));
    let response = combine(stat, de)?;
    state.store(&response, Instant::now());
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_preserves_core_fields() {
        let mut core = Payload::new();
        for key in [
            "timestamp",
            "voidTrader",
            "archonHunt",
            "sortie",
            "duviriCycle",
            "cetusCycle",
            "vallisCycle",
            "cambionCycle",
            "zarimanCycle",
            "earthCycle",
            "fissures",
            "invasions",
            "alerts",
            "events",
            "nightwave",
            "constructionProgress",
        ] {
            core.insert(key.into(), json!({"id": key}));
        }
        let mut input = core.clone();
        for key in [
            "news",
            "conclaveChallenges",
            "darkSectors",
            "persistentEnemies",
            "syndicateMissions",
            "flashSales",
            "simaris",
        ] {
            input.insert(key.into(), json!([1]));
        }
        assert_eq!(trim_warframestat_payload(input), core);
    }

    #[test]
    fn de_fields_preserve_raw_data_and_handle_missing_values() {
        let mut de = Payload::new();
        assert!(extract_de_conquests(&de).is_empty());
        assert_eq!(
            Value::Object(extract_de_fallback(&de)),
            json!({
                "VoidTraders": null, "LiteSorties": null, "Alerts": null, "Invasions": null
            })
        );
        de.insert("Conquests".into(), json!({}));
        assert!(extract_de_conquests(&de).is_empty());
        let missions = json!([{"Type":"CT_LAB"}, {"Type":"CT_HEX"}]);
        de.insert("Conquests".into(), missions.clone());
        let raw = json!({"VoidTraders":[1], "LiteSorties":[2], "Alerts":[3], "Invasions":[4]});
        de.extend(raw.as_object().unwrap().clone());
        assert_eq!(json!(extract_de_conquests(&de)), missions);
        assert_eq!(Value::Object(extract_de_fallback(&de)), raw);
    }

    #[test]
    fn source_combinations_and_errors() {
        let stat = || Ok(Payload::new());
        let de = || Ok(Payload::from_iter([("Conquests".into(), json!([1]))]));
        let both = combine(stat(), de()).unwrap();
        assert_eq!(both["source"], "warframestat+de");
        assert!(both["fetchedAtMs"].is_u64());
        assert_eq!(both["cached"], false);
        assert_eq!(both["errors"], json!([]));
        assert_eq!(both["conquests"], json!([1]));
        assert!(both["deFallback"].is_null());

        let primary = combine(stat(), Err("timeout".into())).unwrap();
        assert_eq!(primary["source"], "warframestat");
        assert!(primary["stat"].is_object());
        assert_eq!(primary["conquests"], json!([]));
        assert!(primary["deFallback"].is_null());
        assert_eq!(primary["errors"], json!(["de: timeout"]));

        let fallback = combine(Err("offline".into()), de()).unwrap();
        assert_eq!(fallback["source"], "de");
        assert!(fallback["stat"].is_null());
        assert!(fallback["deFallback"].is_object());
        assert_eq!(fallback["conquests"], json!([1]));
        assert_eq!(fallback["errors"], json!(["warframestat: offline"]));
        assert_eq!(
            combine(Err("offline".into()), Err("timeout".into())).unwrap_err(),
            "warframestat: offline; de: timeout"
        );
    }

    #[test]
    fn cache_force_and_expiry() {
        let cache = WorldStateCache::default();
        let start = Instant::now();
        assert!(cache.get(false, start).is_none());
        let fresh = json!({"fetchedAtMs": 123, "cached": false});
        cache.store(&fresh, start);
        assert!(cache.get(true, start).is_none());
        assert_eq!(
            cache.get(false, start + Duration::from_millis(59_999)),
            Some(json!({"fetchedAtMs": 123, "cached": true}))
        );
        assert!(cache.get(false, start + Duration::from_secs(60)).is_none());
    }
}

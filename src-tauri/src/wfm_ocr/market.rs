use super::{fetch, valid_slug, Reply, CLIENT};
use serde_json::{json, Value};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, VecDeque},
    future::Future,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

static ORDERS: Cache = Cache::new(30, 40);
static DETAILS: Cache = Cache::new(300, 60);

struct Cache {
    ttl: Duration,
    limit: usize,
    entries: Mutex<VecDeque<(String, Instant, Value)>>,
}

impl Cache {
    const fn new(seconds: u64, limit: usize) -> Self {
        Self {
            ttl: Duration::from_secs(seconds),
            limit,
            entries: Mutex::new(VecDeque::new()),
        }
    }

    fn get(&self, slug: &str, force: Option<bool>, now: Instant) -> Option<Value> {
        if force == Some(true) {
            return None;
        }
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let i = entries.iter().position(|(key, _, _)| key == slug)?;
        let entry = entries.remove(i)?;
        if now.duration_since(entry.1) >= self.ttl {
            return None;
        }
        // Promote hits without renewing the original TTL.
        let mut result = entry.2.clone();
        entries.push_back(entry);
        result["cached"] = json!(true);
        Some(result)
    }

    fn put(&self, slug: String, mut value: Value, now: Instant) -> Value {
        value["cached"] = json!(false);
        value["fetchedAt"] = json!(SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64);
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.retain(|(key, at, _)| key != &slug && now.duration_since(*at) < self.ttl);
        if entries.len() >= self.limit {
            entries.pop_front();
        }
        entries.push_back((slug, now, value.clone()));
        value
    }

    async fn load<F: Future<Output = Reply>>(
        &self,
        slug: &str,
        force: Option<bool>,
        request: F,
    ) -> Reply {
        if !valid_slug(slug) {
            return Err("Invalid WFM slug".into());
        }
        if let Some(hit) = self.get(slug, force, Instant::now()) {
            return Ok(hit);
        }
        let value = request.await?;
        Ok(self.put(slug.to_owned(), value, Instant::now()))
    }
}

fn number(v: &Value) -> Option<u32> {
    v.as_u64()?.try_into().ok()
}

fn market_orders(slug: &str, response: &Value) -> Reply {
    let rows = response["data"].as_array().ok_or("Invalid WFM orders")?;
    let (mut sell, mut buy) = (Vec::new(), Vec::new());
    let mut ranks = BTreeSet::new();
    let mut has_stars = false;
    let (mut ingame_sell, mut ingame_buy) = (0, 0);
    for row in rows {
        let user = &row["user"];
        let Some(status @ ("online" | "ingame")) = user["status"].as_str() else {
            continue;
        };
        if row["visible"] == false {
            continue;
        }
        let (Some(price), Some(quantity)) = (number(&row["platinum"]), number(&row["quantity"]))
        else {
            continue;
        };
        let ingame = status == "ingame";
        let (side, key) = match row["type"].as_str() {
            Some("sell") => {
                ingame_sell += usize::from(ingame);
                (&mut sell, price)
            }
            Some("buy") => {
                ingame_buy += usize::from(ingame);
                (&mut buy, u32::MAX - price)
            }
            _ => continue,
        };
        let rank = number(&row["rank"]);
        ranks.extend(rank);
        let amber = number(&row["amberStars"]);
        let cyan = number(&row["cyanStars"]);
        has_stars |= amber.is_some() || cyan.is_some();
        let updated = row["updatedAt"].as_str().unwrap_or_default();
        let order = json!({
            "id":row["id"].as_str().unwrap_or_default(), "platinum":price, "quantity":quantity,
            "perTrade":number(&row["perTrade"]).unwrap_or(1), "rank":rank,
            "amberStars":amber, "cyanStars":cyan, "updatedAt":updated,
            "user":user["ingameName"].as_str().unwrap_or_default(), "status":status,
            "locale":user["locale"].as_str().unwrap_or_default(),
            "reputation":user["reputation"].as_i64().unwrap_or_default()
        });
        let bucket = (rank, amber, cyan, ingame);
        side.push((bucket, (key, !ingame, Reverse(updated)), order));
    }
    let online_sell = sell.len(); // Includes in-game sellers.
    let top = |rows: Vec<(
        (Option<u32>, Option<u32>, Option<u32>, bool),
        (u32, bool, Reverse<&str>),
        Value,
    )>,
               ingame_limit: usize,
               online_limit: usize| {
        let mut grouped: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (bucket, sort_key, order) in rows {
            grouped.entry(bucket).or_default().push((sort_key, order));
        }
        let mut kept = Vec::new();
        for ((_, _, _, ingame), mut bucket_rows) in grouped {
            bucket_rows.sort_by_key(|r| r.0);
            let limit = if ingame { ingame_limit } else { online_limit };
            kept.extend(bucket_rows.into_iter().take(limit));
        }
        kept.sort_by_key(|r| r.0);
        kept.into_iter().map(|(_, order)| order).collect::<Vec<_>>()
    };
    Ok(json!({
        "slug":slug, "sell":top(sell, 40, 20), "buy":top(buy, 25, 15),
        "ranks":ranks, "hasStars":has_stars, "ingameSellCount":ingame_sell,
        "onlineSellCount":online_sell, "ingameBuyCount":ingame_buy
    }))
}

#[tauri::command]
pub async fn wfm_fetch_market_orders(slug: String, force: Option<bool>) -> Reply {
    ORDERS
        .load(&slug, force, async {
            market_orders(&slug, &fetch(&format!("orders/item/{slug}")).await?)
        })
        .await
}

fn set_item(item: &Value) -> Option<Value> {
    let slug = item["slug"].as_str()?;
    let name = |locale: &str| {
        item["i18n"][locale]["name"]
            .as_str()
            .filter(|s| !s.is_empty())
    };
    let en = name("en").unwrap_or(slug);
    Some(json!({
        "slug":slug, "zh":name("zh-hans").unwrap_or(en), "en":en,
        "ducats":item["ducats"].as_u64().unwrap_or_default(),
        "isRoot":item["setRoot"] == true, "qty":number(&item["quantityInSet"]).unwrap_or(1)
    }))
}

fn stats(series: &Value, limit: usize) -> Vec<Value> {
    let mut points = BTreeMap::new();
    for row in series.as_array().into_iter().flatten() {
        let Some(date) = row["datetime"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        if !["median", "avg_price", "min_price", "max_price", "volume"]
            .iter()
            .all(|k| row[*k].is_number())
        {
            continue;
        }
        points.insert((date, number(&row["mod_rank"])), row);
    }
    // Count newest points per rank, then restore chronological order.
    let mut counts = BTreeMap::new();
    let mut result: Vec<_> = points
        .into_iter()
        .rev()
        .filter(|((_, rank), _)| {
            let count = counts.entry(*rank).or_insert(0usize);
            *count += 1;
            *count <= limit
        })
        .map(|((date, rank), r)| {
            json!([
                date,
                r["median"],
                r["avg_price"],
                r["min_price"],
                r["max_price"],
                r["volume"],
                rank
            ])
        })
        .collect();
    result.reverse();
    result
}

async fn detail<F: Future<Output = Reply>>(slug: &str, get: impl Fn(String) -> F) -> Reply {
    let set = get(format!("v2/item/{slug}/set")).await.unwrap_or_default();
    let items = set["data"]["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let single;
    let target = match items.iter().find(|x| x["slug"] == slug) {
        Some(item) => item,
        None => {
            single = get(format!("v2/item/{slug}")).await?;
            if !single["data"].is_object() {
                return Err("Invalid WFM item".into());
            }
            &single["data"]
        }
    };
    let parts: Vec<_> = if items.len() > 1 {
        items.iter().filter_map(set_item).collect()
    } else {
        Vec::new()
    };
    let statistics = get(format!("v1/items/{slug}/statistics"))
        .await
        .unwrap_or_default();
    let closed = &statistics["payload"]["statistics_closed"];
    Ok(json!({
        "slug":slug, "maxRank":number(&target["maxRank"]).unwrap_or_default(),
        "tradingTax":target["tradingTax"].as_u64().unwrap_or_default(),
        "ducats":target["ducats"].as_u64().unwrap_or_default(),
        "reqMasteryRank":number(&target["reqMasteryRank"]).unwrap_or_default(),
        "maxAmberStars":number(&target["maxAmberStars"]).unwrap_or_default(),
        "maxCyanStars":number(&target["maxCyanStars"]).unwrap_or_default(),
        "setItems":parts, "stats48h":stats(&closed["48hours"],48),
        "stats90d":stats(&closed["90days"],90)
    }))
}

async fn detail_request(path: String) -> Reply {
    let mut request = CLIENT
        .as_ref()
        .map_err(Clone::clone)?
        .get(format!("https://api.warframe.market/{path}"))
        .header("Accept", "application/json")
        .header("Platform", "pc");
    if path.starts_with("v2/") {
        request = request.header("Language", "zh-hans");
    }
    let response = request.send().await.map_err(|e| e.to_string())?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!("WFM HTTP {}", response.status()));
    }
    response.json().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wfm_fetch_item_detail(slug: String, force: Option<bool>) -> Reply {
    DETAILS
        .load(&slug, force, detail(&slug, detail_request))
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::ready;
    use tauri::async_runtime::block_on;

    fn order(side: &str, price: u32, status: &str, date: &str) -> Value {
        json!({"type":side,"id":"abc","platinum":price,"quantity":2,"updatedAt":date,
            "user":{"ingameName":"Tenno","status":status,"locale":"zh-hans","reputation":-1}})
    }

    #[test]
    fn filters_and_sorts_both_sides() {
        let mut rows = Vec::new();
        for side in ["sell", "buy"] {
            let mut hidden = order(side, 1, "ingame", "2026-01-01");
            hidden["visible"] = json!(false);
            hidden["rank"] = json!(3);
            hidden["amberStars"] = json!(1);
            rows.push(hidden);
            rows.push(order(side, 10, "offline", "2026-01-01"));
            rows.push(order(side, 10, "online", "2026-01-03"));
            rows.push(order(side, 10, "ingame", "2026-01-01"));
            rows.push(order(side, 10, "ingame", "2026-01-02"));
            let mut best = order(
                side,
                if side == "sell" { 9 } else { 11 },
                "online",
                "2026-01-01",
            );
            best["rank"] = json!(if side == "sell" { 10 } else { 0 });
            best["perTrade"] = json!(2);
            rows.push(best);
        }
        let v = market_orders("mod", &json!({"data":rows})).unwrap();
        assert_eq!(v["ranks"], json!([0, 10]));
        assert_eq!(v["hasStars"], false);
        assert_eq!(v["ingameSellCount"], 2);
        assert_eq!(v["onlineSellCount"], 4);
        assert_eq!(v["ingameBuyCount"], 2);
        for (side, price) in [("sell", 9), ("buy", 11)] {
            let list = &v[side];
            assert_eq!(list.as_array().unwrap().len(), 4);
            assert_eq!(list[0]["platinum"], price);
            assert_eq!(list[0]["perTrade"], 2);
            assert_eq!(
                list[1],
                json!({"id":"abc","platinum":10,"quantity":2,"perTrade":1,
                "rank":null,"amberStars":null,"cyanStars":null,"updatedAt":"2026-01-02",
                "user":"Tenno","status":"ingame","locale":"zh-hans","reputation":-1})
            );
            assert_eq!(list[2]["updatedAt"], "2026-01-01");
            assert_eq!(list[3]["status"], "online");
        }
    }

    #[test]
    fn aggregates_before_truncation() {
        let mut rows = Vec::new();
        for i in 1..=50 {
            rows.push(order("sell", i, "ingame", ""));
            rows.push(order("buy", i, "ingame", ""));
        }
        let v = market_orders("test", &json!({"data":rows})).unwrap();
        assert_eq!(v["sell"].as_array().unwrap().len(), 40);
        assert_eq!(v["buy"].as_array().unwrap().len(), 25);
        assert_eq!(v["sell"][39]["platinum"], 40);
        assert_eq!(v["buy"][24]["platinum"], 26);
        assert_eq!(v["ingameSellCount"], 50);
        assert_eq!(v["ingameBuyCount"], 50);
    }

    #[test]
    fn preserves_max_rank_sell_and_rank_zero_buy_orders() {
        let mut rows = Vec::new();
        // 55 cheap R0 sell orders + 45 expensive R5 sell orders (like Arcane Hot Shot)
        for i in 1..=55 {
            let mut r0 = order("sell", 10 + i, "ingame", "");
            r0["rank"] = json!(0);
            rows.push(r0);
        }
        for i in 1..=45 {
            let mut r5 = order("sell", 220 + i, "ingame", "");
            r5["rank"] = json!(5);
            rows.push(r5);
        }
        // 30 high R5 buy orders + 10 lower R0 buy orders
        for i in 1..=30 {
            let mut b5 = order("buy", 200 + i, "ingame", "");
            b5["rank"] = json!(5);
            rows.push(b5);
        }
        for i in 1..=10 {
            let mut b0 = order("buy", 5 + i, "ingame", "");
            b0["rank"] = json!(0);
            rows.push(b0);
        }
        let v = market_orders("arcane_hot_shot", &json!({"data":rows})).unwrap();
        let sells = v["sell"].as_array().unwrap();
        let buys = v["buy"].as_array().unwrap();
        let r0_sells: Vec<_> = sells.iter().filter(|o| o["rank"] == 0).collect();
        let r5_sells: Vec<_> = sells.iter().filter(|o| o["rank"] == 5).collect();
        let r0_buys: Vec<_> = buys.iter().filter(|o| o["rank"] == 0).collect();
        let r5_buys: Vec<_> = buys.iter().filter(|o| o["rank"] == 5).collect();
        assert_eq!(r0_sells.len(), 40);
        assert_eq!(r5_sells.len(), 40);
        assert_eq!(r0_sells[0]["platinum"], 11);
        assert_eq!(r5_sells[0]["platinum"], 221);
        assert_eq!(r5_buys.len(), 25);
        assert_eq!(r0_buys.len(), 10);
        assert_eq!(r5_buys[0]["platinum"], 230);
        assert_eq!(r0_buys[0]["platinum"], 15);
        assert_eq!(v["ranks"], json!([0, 5]));
        assert_eq!(v["ingameSellCount"], 100);
        assert_eq!(v["ingameBuyCount"], 40);
    }

    #[test]
    fn preserves_ingame_orders_and_star_buckets() {
        let mut rows = Vec::new();
        // 45 cheap web-online sellers should not crowd out in-game sellers
        for i in 1..=45 {
            let mut o = order("sell", i, "online", "");
            o["amberStars"] = json!(0);
            o["cyanStars"] = json!(0);
            rows.push(o);
        }
        for i in 1..=10 {
            let mut o = order("sell", 100 + i, "ingame", "");
            o["amberStars"] = json!(2);
            o["cyanStars"] = json!(2);
            rows.push(o);
        }
        let v = market_orders("ayatan_anasa_sculpture", &json!({"data":rows})).unwrap();
        let sells = v["sell"].as_array().unwrap();
        let online_empty: Vec<_> = sells
            .iter()
            .filter(|o| o["status"] == "online" && o["amberStars"] == 0)
            .collect();
        let ingame_full: Vec<_> = sells
            .iter()
            .filter(|o| o["status"] == "ingame" && o["amberStars"] == 2)
            .collect();
        assert_eq!(online_empty.len(), 20);
        assert_eq!(ingame_full.len(), 10);
        assert_eq!(v["hasStars"], true);
    }

    #[test]
    fn stats_keeps_latest_points_per_rank() {
        let date = |i: usize| format!("2026-01-{:02}T{:02}:00:00Z", 1 + i / 24, i % 24);
        let mut rows = Vec::new();
        for i in (0..100).rev() {
            for (rank, price) in [(5, 130), (0, 7)] {
                rows.push(json!({
                    "datetime":date(i), "mod_rank":rank, "median":price,
                    "avg_price":price, "min_price":price, "max_price":price, "volume":i
                }));
            }
        }
        rows.push(rows[0].clone());
        let series = Value::Array(rows);
        for limit in [48, 90] {
            let points = stats(&series, limit);
            assert_eq!(points.len(), 2 * limit);
            for (i, pair) in (100 - limit..100).zip(points.chunks_exact(2)) {
                assert_eq!(pair[0], json!([date(i), 7, 7, 7, 7, i, 0]));
                assert_eq!(pair[1], json!([date(i), 130, 130, 130, 130, i, 5]));
            }
        }
    }

    #[test]
    fn selects_requested_part_and_compacts_stats() {
        let series: Vec<_> = (0..100)
            .rev()
            .map(|i| {
                json!({
                    "datetime":format!("2026-01-{:02}T{:02}:00:00Z",1+i/24,i%24),
                    "median":50,"avg_price":52.3,"min_price":45,"max_price":60,"volume":12
                })
            })
            .collect();
        let mut duplicate = series[0].clone();
        duplicate["median"] = json!(88);
        let mut series = series;
        series.insert(0, duplicate);
        series.push(json!({"datetime":"bad"}));
        let v = block_on(detail("part", |path| {
            ready(match path.as_str() {
                "v2/item/part/set" => Ok(json!({"data":{"items":[
                    {"slug":"root","setRoot":true,"i18n":{"en":{"name":"Root"}}},
                    {"slug":"part","quantityInSet":2,"ducats":65,"reqMasteryRank":7,
                     "i18n":{"zh-hans":{"name":"部件"},"en":{"name":"Part"}}}
                ]}})),
                "v1/items/part/statistics" => Ok(json!({"payload":{"statistics_closed":{
                    "48hours":series,"90days":series
                }}})),
                _ => panic!("unexpected {path}"),
            })
        }))
        .unwrap();
        assert_eq!(v["ducats"], 65);
        assert_eq!(v["reqMasteryRank"], 7);
        assert_eq!(
            v["setItems"],
            json!([
                {"slug":"root","isRoot":true,"zh":"Root","en":"Root","qty":1,"ducats":0},
                {"slug":"part","isRoot":false,"zh":"部件","en":"Part","qty":2,"ducats":65}
            ])
        );
        for (key, len) in [("stats48h", 48), ("stats90d", 90)] {
            assert_eq!(v[key].as_array().unwrap().len(), len);
            assert_eq!(
                v[key][len - 1],
                json!(["2026-01-05T03:00:00Z", 50, 52.3, 45, 60, 12, null])
            );
            assert_eq!(v[key][len - 2][0], "2026-01-05T02:00:00Z");
        }
    }

    #[test]
    fn falls_back_to_single_and_tolerates_statistics_failure() {
        for set in [Err("404".into()), Ok(json!({"data":{"items":[]}}))] {
            let v = block_on(detail("mod", |path| {
                ready(match path.as_str() {
                    "v2/item/mod/set" => set.clone(),
                    "v2/item/mod" => {
                        Ok(json!({"data":{"slug":"mod","maxRank":10,"tradingTax":8000}}))
                    }
                    "v1/items/mod/statistics" => Err("timeout".into()),
                    _ => panic!("unexpected {path}"),
                })
            }))
            .unwrap();
            assert_eq!(
                v,
                json!({"slug":"mod","maxRank":10,"tradingTax":8000,"ducats":0,
                "reqMasteryRank":0,"maxAmberStars":0,"maxCyanStars":0,
                "setItems":[],"stats48h":[],"stats90d":[]})
            );
        }
    }

    #[test]
    fn cache_expiry_force_and_lru() {
        for (config, seconds, limit) in [(&ORDERS, 30, 40), (&DETAILS, 300, 60)] {
            assert_eq!(config.ttl, Duration::from_secs(seconds));
            assert_eq!(config.limit, limit);
            let cache = Cache::new(seconds, limit);
            let now = Instant::now();
            let first = cache.put("a".into(), json!({}), now);
            assert_eq!(first["cached"], false);
            let expiry = now + config.ttl;
            let hit = cache
                .get("a", Some(false), expiry - Duration::from_millis(1))
                .unwrap();
            assert_eq!(hit["cached"], true);
            assert_eq!(hit["fetchedAt"], first["fetchedAt"]);
            assert!(cache.get("a", None, expiry).is_none());
            for i in 0..limit {
                cache.put(i.to_string(), json!({}), now);
            }
            assert!(cache.get("0", None, now).is_some());
            cache.put("new".into(), json!({}), now);
            assert!(cache.get("1", None, now).is_none());
            let fresh =
                block_on(cache.load("0", Some(true), ready(Ok(json!({"version":2}))))).unwrap();
            assert_eq!(fresh["cached"], false);
            let hit = block_on(cache.load("0", None, async { panic!("cache miss") })).unwrap();
            assert_eq!(hit["version"], 2);
            assert_eq!(hit["cached"], true);
        }
    }

    #[test]
    fn rejects_invalid_slugs_before_network() {
        assert!(block_on(wfm_fetch_market_orders("../".into(), Some(true))).is_err());
        assert!(block_on(wfm_fetch_item_detail("".into(), None)).is_err());
    }
}

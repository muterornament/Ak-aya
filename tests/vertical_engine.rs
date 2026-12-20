use akshaya_search::index::Index;
use anyhow::Result;
use serde_json::json;
use std::fs;
#[test]
fn listings_import_search_update_and_rollback() -> Result<()> {
    let folder = std::env::temp_dir().join(format!("akshaya-vertical-{}", std::process::id()));
    fs::create_dir_all(&folder)?;
    let feed = folder.join("feed.jsonl");
    let mut index = Index::open(folder.join("index.sqlite"))?;
    let place = |id: &str, lat: f64, lon: f64| json!({"kind":"place","external_id":id,"source_url":"https://example.org/places","title":"Book shop","description":"library and books","observed_at":1700000000,"latitude":lat,"longitude":lon});
    let product = |id: &str, cur: &str, price: i64| json!({"kind":"product","external_id":id,"source_url":"https://example.org/products","title":"Laptop","description":"refurbished notebook","observed_at":1700000000,"currency":cur,"price_minor":price});
    let rows = [
        place("near", 0.0, -179.99),
        place("far", 0.0, 150.0),
        product("cheap", "INR", 30000),
        product("expensive", "INR", 50000),
        product("usd", "USD", 100),
    ];
    fs::write(
        &feed,
        rows.iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join("\n"),
    )?;
    assert_eq!(index.import_listings(&feed)?, 5);
    let nearby = index.local_search("book", 0.0, 179.99, 5.0, 10)?;
    assert_eq!(nearby.len(), 1);
    assert_eq!(nearby[0].listing.external_id, "near");
    assert!(nearby[0].distance_km.unwrap() < 3.0);
    let offers = index.shopping_search("laptop", "INR", true, 10)?;
    assert_eq!(offers.len(), 2);
    assert_eq!(offers[0].listing.price_minor, Some(30000));
    assert_eq!(offers[0].listing.observed_at, 1700000000);
    let mut changed = product("cheap", "INR", 20000);
    changed["observed_at"] = json!(1700000001);
    changed["title"] = json!("Desktop");
    fs::write(&feed, changed.to_string())?;
    index.import_listings(&feed)?;
    assert_eq!(index.shopping_search("laptop", "INR", true, 10)?.len(), 1);
    fs::write(
        &feed,
        format!(
            "{}\n{}",
            product("new", "INR", 100),
            place("invalid", 100.0, 0.0)
        ),
    )?;
    assert!(index.import_listings(&feed).is_err());
    assert_eq!(index.shopping_search("laptop", "INR", true, 10)?.len(), 1);
    index.check_index()?;
    index.optimize_index()?;
    index.check_index()?;
    drop(index);
    fs::remove_dir_all(folder)?;
    Ok(())
}

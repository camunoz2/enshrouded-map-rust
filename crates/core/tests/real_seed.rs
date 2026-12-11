//! Loads the seed the importer produced, if there is one. Skipped otherwise,
//! since data/seed.json is generated and not checked in.

use enshrouded_core::{seed::Seed, Db, WORLD_SIZE};

#[test]
fn real_seed_loads_and_is_on_the_map() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/seed.json");
    let Ok(json) = std::fs::read_to_string(path) else {
        eprintln!("no data/seed.json; run the importer to enable this test");
        return;
    };
    let seed: Seed = serde_json::from_str(&json).unwrap();
    for m in &seed.markers {
        assert!(
            (0.0..=WORLD_SIZE).contains(&m.x) && (0.0..=WORLD_SIZE).contains(&m.y),
            "{} at ({}, {}) is off the map",
            m.wiki_id,
            m.x,
            m.y
        );
    }

    let mut db = Db::open_in_memory().unwrap();
    let report = db.apply_seed_json_if_changed(&json).unwrap().unwrap();
    assert_eq!(report.upserted, seed.markers.len());
    assert_eq!(db.wiki_pin_count().unwrap() as usize, seed.markers.len());
    assert!(db.list_categories().unwrap().iter().any(|c| c.kind == "lore"));
}

use std::collections::{BTreeMap, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Instant;

use crate::platforms::get_adapter;
use crate::session_service::DASHBOARD_PLATFORM_NAMES;
use crate::settings::AppSettings;

fn sample_indices(len: usize, want: usize) -> Vec<usize> {
    if len <= want {
        return (0..len).collect();
    }
    (0..want).map(|i| i * (len - 1) / (want - 1)).collect()
}

#[test]
#[ignore]
fn real_data_audit() {
    let settings = AppSettings::default();
    let alias = HashMap::new();
    let want = std::env::var("MF_AUDIT_DETAILS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40usize);
    let only = std::env::var("MF_AUDIT_PLATFORM").ok();

    for platform in DASHBOARD_PLATFORM_NAMES {
        if only.as_deref().is_some_and(|name| name != platform) {
            continue;
        }
        let adapter = match get_adapter(platform, &settings) {
            Ok(adapter) => adapter,
            Err(error) => {
                println!("{platform:13} ADAPTER ERROR {error}");
                continue;
            }
        };
        let started = Instant::now();
        let list = match catch_unwind(AssertUnwindSafe(|| adapter.list_sessions(&alias, None, 0))) {
            Ok(list) => list,
            Err(_) => {
                println!("{platform:13} LIST PANIC");
                continue;
            }
        };
        let list_ms = started.elapsed().as_millis();
        let started = Instant::now();
        let key_count = adapter.list_session_keys().map_or(0, |keys| keys.len());
        let keys_cold_ms = started.elapsed().as_millis();
        let started = Instant::now();
        let _ = adapter.list_session_keys();
        let keys_warm_ms = started.elapsed().as_millis();
        let started = Instant::now();
        let stubs = list
            .items
            .iter()
            .filter(|item| adapter.is_empty_session(&item.session_key))
            .count();
        let probe_ms = started.elapsed().as_millis();
        let no_title = list
            .items
            .iter()
            .filter(|item| item.display_title.trim().is_empty())
            .count();
        let bad_time = list
            .items
            .iter()
            .filter(|item| item.updated_at.parse::<i64>().map_or(true, |ms| ms < 1_000_000_000_000))
            .count();

        let (mut failed, mut panicked, mut empty, mut blocks, mut editable, mut tools) =
            (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        let mut roles: BTreeMap<String, usize> = BTreeMap::new();
        let mut errors: BTreeMap<String, usize> = BTreeMap::new();
        let mut slowest = 0u128;
        let indices = sample_indices(list.items.len(), want);
        for index in &indices {
            let item = &list.items[*index];
            let started = Instant::now();
            let detail = catch_unwind(AssertUnwindSafe(|| {
                adapter.get_session_detail(&item.session_key, &alias)
            }));
            slowest = slowest.max(started.elapsed().as_millis());
            match detail {
                Err(_) => panicked += 1,
                Ok(Err(error)) => {
                    failed += 1;
                    let short: String = error.chars().take(160).collect();
                    *errors.entry(short).or_default() += 1;
                }
                Ok(Ok(detail)) => {
                    let is_empty = detail.blocks.is_empty();
                    if is_empty != adapter.is_empty_session(&item.session_key) {
                        println!("{:13}   probe disagrees: {}", "", item.session_key);
                    }
                    if is_empty {
                        empty += 1;
                    }
                    blocks += detail.blocks.len();
                    for block in &detail.blocks {
                        *roles.entry(block.role.clone()).or_default() += 1;
                        editable += usize::from(block.editable);
                        tools += block.tool_calls.len();
                    }
                }
            }
        }
        println!(
            "{platform:13} total={} listed={} list_ms={list_ms} keys={key_count} keys_ms={keys_cold_ms}/{keys_warm_ms} stubs={stubs} probe_ms={probe_ms} no_title={no_title} bad_time={bad_time} | sampled={} failed={failed} panicked={panicked} empty={empty} blocks={blocks} editable={editable} tools={tools} slowest_ms={slowest} roles={roles:?}",
            list.total,
            list.items.len(),
            indices.len(),
        );
        for (error, count) in errors.iter().take(4) {
            println!("{:13}   x{count} {error}", "");
        }
    }
}

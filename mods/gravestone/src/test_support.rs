//! Shared fixtures for the unit tests.
//!
//! The fake parts table and its resolved item names are thread-local: each test
//! thread completes the table once, with the same fixture ids.
use std::cell::OnceCell;

use mod_api::prelude::ItemsHost;
use mod_api::testing::FakeHost;
use mod_api::{Identifier, ItemStack};

thread_local! {
    static ITEMS: OnceCell<()> = const { OnceCell::new() };
}

pub(crate) fn ensure_items() {
    ITEMS.with(|items| {
        items.get_or_init(|| {
            let mut host = FakeHost::new();
            let ids = [
                "minecraft:stone",
                "minecraft:stick",
                "minecraft:diamond_sword",
            ]
            .into_iter()
            .map(|id| Identifier::parse(id).expect("valid fixture id"));
            host.registries
                .resolve_items(ids)
                .expect("fixture items resolve");
        });
    });
}

pub(crate) fn host() -> FakeHost {
    ensure_items();
    FakeHost::new()
}

pub(crate) fn stack(host: &FakeHost, id: &str, count: u32) -> ItemStack {
    let identifier = Identifier::parse(id).expect("valid fixture id");
    let key = host.item_key(&identifier).expect("fixture item resolved");
    ItemStack::new(key, count).expect("nonzero fixture count")
}

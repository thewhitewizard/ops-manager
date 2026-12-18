//! Cleans up the Docker engine of a local server.

mod support;

use ops_core::{
    Error,
    docker::{Choice, Fate, Item, Leftovers},
};
use support::*;

async fn leftovers(bench: &Bench) -> Leftovers {
    bench.workspace.docker_leftovers("web").await.unwrap()
}

#[tokio::test]
async fn never_connects_to_clean_up() {
    let bench = Bench::new(trusting()).await;
    let list = bench.workspace.docker_leftovers("web").await;
    assert!(matches!(list, Err(Error::NotConnected(_))));
    let choice = Choice {
        build_cache: true,
        ..Default::default()
    };
    let cleaned = bench.workspace.clean_up_docker("web", &choice).await;
    assert!(matches!(cleaned, Err(Error::NotConnected(_))));
}

#[tokio::test]
async fn deletes_what_was_chosen_and_reports_refusals() {
    let bench = Bench::new(trusting()).await;
    let _shell = bench.open("web").await.unwrap();
    let before = leftovers(&bench).await;
    let usage = bench.workspace.docker_usage("web").await.unwrap();
    let disk = bench.workspace.disks("web").await.unwrap()[0].used;
    assert!(before.build_cache > 0 && before.unnamed.count > 0);
    let reference = |name: &str| {
        let mut images = before.images.iter();
        let image = images.find(|image| image.reference.as_str().contains(name));
        image.unwrap().reference.clone()
    };
    let (taken, old) = (reference("bookshop-web"), reference("postgres"));

    let choice = Choice {
        images: vec![taken.clone(), old.clone()],
        unnamed: false,
        build_cache: true,
    };
    let cleaned = bench.workspace.clean_up_docker("web", &choice).await;
    let cleaned = cleaned.unwrap();
    let [refused, deleted, cache] = &cleaned[..] else {
        panic!("{cleaned:?}");
    };
    let image = Item::Image {
        reference: taken.clone(),
    };
    assert_eq!(refused.item, image);
    assert!(matches!(&refused.fate, Fate::Refused { reason } if reason.contains("is using")));
    assert_eq!(deleted.fate, Fate::Deleted { freed: None });
    assert_eq!(cache.item, Item::BuildCache);
    let freed = Some(before.build_cache);
    assert_eq!(cache.fate, Fate::Deleted { freed });

    let after = leftovers(&bench).await;
    assert_eq!(after.build_cache, 0);
    assert_eq!(after.unnamed, before.unnamed, "nobody chose them");
    let left: Vec<_> = after.images.iter().map(|image| &image.reference).collect();
    assert!(left.contains(&&taken) && !left.contains(&&old));
    let usage_after = bench.workspace.docker_usage("web").await.unwrap();
    assert!(usage_after.images.size < usage.images.size);
    assert!(bench.workspace.disks("web").await.unwrap()[0].used < disk);
}

//! A VRM's meta in words, from the 1.0 shape and from a 0.x file's (through omuzaki's mapping).

use omuzaki_io_api::{AvatarPermission, CommercialUsage, CreditNotation, Vrm0Meta, VrmMeta};

use super::Meta;

#[test]
fn a_0x_cc0_meta_reads_as_cc0_for_everyone() {
    let wire = serde_json::json!({
        "title": "Cool Tiger",
        "version": "1.0",
        "author": "Polygonal Mind",
        "licenseName": "CC0",
        "allowedUserName": "Everyone",
        "commercialUssageName": "Allow",
    });
    let v0: Vrm0Meta = serde_json::from_value(wire).expect("a 0.x meta");
    let provenance = v0.imported_provenance(Some("tiger.vrm"));
    let meta = Meta::from_parts(&v0.to_meta(None), Some(&provenance));
    assert_eq!(meta.title, "Cool Tiger");
    assert_eq!(meta.authors, ["Polygonal Mind"]);
    assert_eq!(meta.license, "CC0-1.0");
    assert_eq!(meta.avatar_use, "everyone");
    assert_eq!(meta.commercial, "personal, profit");
    assert!(meta.redistribution, "{meta:?}");
    assert_eq!(meta.credit, None, "CC0 asks no credit");
    let line = meta.line();
    assert!(
        line.starts_with("Cool Tiger 1.0 by Polygonal Mind; CC0-1.0; avatar: everyone"),
        "{line}"
    );
    assert!(line.contains("redistribution allowed"), "{line}");
}

#[test]
fn a_restrictive_1_0_meta_says_so_and_carries_its_credit() {
    let mut v1 = VrmMeta::default();
    v1.name = "Fox".into();
    v1.authors = vec!["A".into(), "B".into()];
    v1.license_url = "https://vrm.dev/licenses/1.0/".into();
    v1.terms.avatar_permission = AvatarPermission::OnlyAuthor;
    v1.terms.commercial_usage = CommercialUsage::PersonalNonProfit;
    v1.terms.credit_notation = CreditNotation::Required;
    v1.terms.allow_redistribution = false;
    let provenance = v1.imported_provenance(Some("fox.vrm"));
    let meta = Meta::from_parts(&v1, Some(&provenance));
    assert_eq!(meta.license, "LicenseRef-VRM-Public-License-1.0");
    assert_eq!(meta.avatar_use, "only the author");
    assert_eq!(meta.commercial, "personal, non-profit");
    assert!(!meta.redistribution);
    assert_eq!(meta.modification, "no modification");
    let credit = meta.credit.clone().expect("a required credit line");
    assert!(
        credit.contains("Fox") && credit.contains("A, B"),
        "{credit}"
    );
    let line = meta.line();
    assert!(line.contains("no redistribution"), "{line}");
    assert!(line.contains("; credit: "), "{line}");
}

#[test]
fn a_meta_with_no_record_reads_as_unknown_and_untitled() {
    let meta = Meta::from_parts(&VrmMeta::default(), None);
    assert_eq!(meta.license, "LicenseRef-Unknown");
    assert!(
        meta.line().starts_with("untitled; LicenseRef-Unknown"),
        "{}",
        meta.line()
    );
}

use super::*;

#[test]
fn projects_accept_missing_null_and_boolean_distribution() {
    let base = serde_json::json!({
        "id": 1, "name": "Mod", "slug": "mod", "summary": "", "status": 4,
        "downloadCount": 0, "isFeatured": false, "primaryCategoryId": 0,
        "categories": [], "authors": [], "mainFileId": 0, "latestFiles": [],
        "latestFilesIndexes": [], "dateCreated": "", "dateModified": "",
        "dateReleased": "", "isAvailable": true
    });
    let parse = |value: Option<serde_json::Value>| {
        let mut data = base.clone();
        if let Some(value) = value {
            data["allowModDistribution"] = value;
        }
        serde_json::from_value::<CurseForgeProject>(data)
            .unwrap()
            .allow_mod_distribution
    };
    assert_eq!(parse(None), None);
    assert_eq!(parse(Some(serde_json::Value::Null)), None);
    assert_eq!(parse(Some(true.into())), Some(true));
    assert_eq!(parse(Some(false.into())), Some(false));
}

use anyhow::Result;
use catalog::{Catalog, Patch, Query};
use std::fs;

#[test]
fn scoped_search_and_atomic_edits_survive_reindex() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("catalog");
    let cat = Catalog::open(&data)?;
    let mut ids = Vec::new();
    for name in ["first", "second"] {
        let dir = temp.path().join(name);
        fs::create_dir_all(dir.join("素材"))?;
        fs::write(dir.join("素材/Evening.txt"), "same bytes")?;
        let lib = cat.add_library(name, &dir)?;
        let p = cat.import(lib.id, &[dir], false, |_| true)?;
        assert_eq!((p.done, p.failed), (1, 0), "{p:?}");
        ids.push(lib.id);
    }
    let mut q = Query {
        duplicates: true,
        ..Default::default()
    };
    let shared = cat.query(&q)?;
    assert_eq!(shared.total, 2);
    q.libraries = vec![ids[0]];
    assert_eq!(cat.query(&q)?.total, 0);
    let a = &shared.items[0];
    let b = &shared.items[1];
    cat.patch(
        &[a.id],
        &Patch {
            tags: Some(vec![" 巴厘岛 ".into(), "巴厘岛".into()]),
            note: Some("编辑 Ocean".into()),
            rating: Some(5),
            expected_revision: Some(a.revision),
            ..Default::default()
        },
    )?;
    let failed = cat.patch(
        &[b.id, a.id],
        &Patch {
            favorite: Some(true),
            expected_revision: Some(a.revision),
            ..Default::default()
        },
    );
    assert!(failed.is_err());
    assert!(!cat.get(b.id)?.favorite);
    assert_eq!(
        cat.import(a.library_id, std::slice::from_ref(&a.path), false, |_| true)?
            .skipped,
        1
    );
    fs::write(&a.path, "new bytes with different size")?;
    assert_eq!(
        cat.import(a.library_id, std::slice::from_ref(&a.path), false, |_| true)?
            .done,
        1
    );
    drop(cat);
    let cat = Catalog::open(&data)?;
    let result = cat.query(&Query {
        text: "编辑 ocean 巴厘岛".into(),
        tag: "巴厘岛".into(),
        folder: "素材".into(),
        min_rating: 4,
        ..Default::default()
    })?;
    assert_eq!(result.total, 1);
    assert_eq!(result.items[0].id, a.id);
    assert_eq!(cat.facets(&[])?.tags, vec![("巴厘岛".into(), 1)]);
    cat.patch(
        &[a.id],
        &Patch {
            trashed: Some(true),
            ..Default::default()
        },
    )?;
    assert_eq!((cat.facets(&[])?.all, cat.facets(&[])?.trashed), (1, 1));
    cat.remove_library(a.library_id)?;
    assert!(cat.get(a.id).is_err());
    assert_eq!(
        fs::read_to_string(&a.path)?,
        "new bytes with different size"
    );
    let replacement = cat.add_library("fresh", temp.path())?;
    assert!(replacement.id > a.library_id);
    Ok(())
}

#[test]
fn library_copy_respects_private_folders_and_keeps_originals() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("storage");
    let root = temp.path().join("Studio.library");
    let cat = Catalog::open(&data)?;
    let art = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32"><rect width="64" height="32" fill="#ff0000"/></svg>"##;
    for (id, folders, deleted) in [
        ("one", vec!["a", "b"], false),
        ("two", vec!["a", "x"], false),
        ("three", vec!["a"], true),
    ] {
        let dir = root.join("images").join(format!("{id}.info"));
        fs::create_dir_all(&dir)?;
        fs::write(dir.join(format!("{id}.svg")), art)?;
        fs::write(dir.join(format!("{id}_thumbnail.png")), b"cached preview")?;
        let meta = serde_json::json!({"name":id,"ext":"svg","tags":["纹理"],"star":4,
            "annotation":"warm","folders":folders,"isDeleted":deleted});
        fs::write(dir.join("metadata.json"), meta.to_string())?;
    }
    fs::write(
        root.join("metadata.json"),
        r#"{"folders":[{"id":"a","name":"A","children":[{"id":"b","name":"B"}]},{"id":"c","name":"Private","password":"locked","children":[{"id":"x","name":"Hidden"}]}]}"#,
    )?;
    let lib = cat.add_library("Studio", &root)?;
    let result = cat.import(lib.id, std::slice::from_ref(&root), true, |_| true)?;
    assert_eq!((result.done, result.failed), (1, 0), "{result:?}");
    assert_eq!(
        cat.import(lib.id, std::slice::from_ref(&root), true, |_| true)?
            .done,
        0
    );
    let page = cat.query(&Query {
        folder: "A/B".into(),
        ..Default::default()
    })?;
    assert_eq!(page.total, 1);
    let item = &page.items[0];
    assert_eq!(
        (item.width, item.height, item.rating, item.note.as_str()),
        (64, 32, 4, "warm")
    );
    assert!(
        item.path
            .starts_with(dunce::canonicalize(&data)?.join("originals"))
    );
    assert!(cat.thumbnail(item.id)?.is_file());
    assert_eq!(
        cat.query(&Query {
            color: "#ff0000".into(),
            ..Default::default()
        })?
        .total,
        1
    );
    cat.remove_library(lib.id)?;
    assert_eq!(fs::read_to_string(&item.path)?, art);
    assert_eq!(
        fs::read_to_string(root.join("images/one.info/one.svg"))?,
        art
    );
    Ok(())
}

#[test]
fn confirmed_batch_checks_each_snapshot_before_commit() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cat = Catalog::open(&root.path().join("data"))?;
    let folder = root.path().join("source");
    fs::create_dir(&folder)?;
    for file in ["first.txt", "second.txt"] {
        fs::write(folder.join(file), file)?;
    }
    let lib = cat.add_library("studio", &folder)?;
    cat.import(lib.id, &[folder], false, |_| true)?;
    let assets = cat.query(&Query::default())?.items;
    let ids: Vec<_> = assets.iter().map(|a| a.id).collect();
    let mut pending = Patch {
        folder: Some("Board A".into()),
        expected_revisions: assets.iter().map(|a| (a.id, a.revision)).collect(),
        ..Default::default()
    };
    cat.patch(
        &ids[1..],
        &Patch {
            note: Some("Reviewed".into()),
            ..Default::default()
        },
    )?;
    assert!(cat.patch(&ids, &pending).is_err());
    assert_eq!(cat.get(ids[0])?.folder, "");
    pending
        .expected_revisions
        .insert(ids[1], cat.get(ids[1])?.revision);
    cat.patch(&ids, &pending)?;
    assert_eq!(cat.get(ids[1])?.note, "Reviewed");
    assert_eq!(cat.get(ids[0])?.folder, "Board A");
    Ok(())
}

use crate::old_data::{free_folder, set_aside};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn app_data_with(files: &[&str]) -> PathBuf {
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "kursal-old-data-test-{}-{unique}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);

    for file in files {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, file).unwrap();
    }

    root
}

fn all_exist(root: &Path, files: &[&str]) -> bool {
    files
        .iter()
        .all(|file| fs::read_to_string(root.join(file)).is_ok_and(|text| text == *file))
}

const SHARED: [&str; 3] = [
    "incoming/contact/offer/photo.png",
    "outgoing/contact/offer/notes.txt",
    "avatars/face.webp",
];

#[test]
fn an_account_is_set_aside_without_touching_keys_or_earlier_folders() {
    let root = app_data_with(&["kursal.db", "master.key", SHARED[0], SHARED[1], SHARED[2]]);
    let earlier = free_folder(&root);
    fs::create_dir(&earlier).unwrap();
    fs::write(earlier.join("kursal.db"), "earlier").unwrap();

    assert!(set_aside(&root, "kursal.db", true, &earlier).is_err());
    assert!(all_exist(&root, &["kursal.db"]) && all_exist(&root, &SHARED));

    let folder = free_folder(&root);
    assert_ne!(folder, earlier);
    set_aside(&root, "kursal.db", true, &folder).unwrap();

    assert!(all_exist(&folder, &["kursal.db"]) && all_exist(&folder, &SHARED));
    assert!(all_exist(&root, &["master.key"]));
    assert!(!root.join("kursal.db").exists() && !root.join("incoming").exists());
    assert_eq!(
        fs::read_to_string(earlier.join("kursal.db")).unwrap(),
        "earlier"
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_failed_move_undoes_the_earlier_ones() {
    let unmovable = "nested/kursal.db";
    let root = app_data_with(&[unmovable, SHARED[0], SHARED[1], SHARED[2]]);
    let folder = free_folder(&root);

    assert!(set_aside(&root, unmovable, true, &folder).is_err());

    assert!(all_exist(&root, &[unmovable]) && all_exist(&root, &SHARED));
    assert!(!folder.exists());

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn other_profiles_keep_their_data() {
    for (db_name, other, is_default) in [
        ("kursal.db", "work.db", true),
        ("work.db", "kursal.db", false),
    ] {
        let root = app_data_with(&[db_name, other, SHARED[0], SHARED[1], SHARED[2]]);
        let folder = free_folder(&root);

        set_aside(&root, db_name, is_default, &folder).unwrap();

        assert!(all_exist(&folder, &[db_name]));
        assert!(all_exist(&root, &[other]) && all_exist(&root, &SHARED));

        fs::remove_dir_all(root).unwrap();
    }
}

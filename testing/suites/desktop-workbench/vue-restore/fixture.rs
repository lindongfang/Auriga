//! IVS-016: Windows-only developer fixture. Run exclusively via run.ps1.
//! No production CLI terminal, command, arbitrary data path or key input.
use std::{env, fs, io::Cursor, os::windows::fs::MetadataExt, path::Path, process::ExitCode};

use auriga_node::test_support::{
    BlobReadOutcome,
    backup::{
        BACKUP_FORMAT_VERSION, RESTORE_CONFIRM_PHRASE, RestoreIdentityMode,
        restore_backup_with_terminal, verify_backup,
    },
    blob_file_path, read_blob_range_from_dir,
};

type Check = Result<(), &'static str>;

fn require(ok: bool, error: &'static str) -> Check {
    if ok { Ok(()) } else { Err(error) }
}

fn plain(file: &Path, directory: bool) -> Check {
    let meta = fs::symlink_metadata(file).map_err(|_| "metadata")?;
    require(
        meta.file_attributes() & 0x400 == 0
            && if directory {
                meta.is_dir()
            } else {
                meta.is_file()
            },
        "unsafe-path",
    )
}

fn restore(case_root: &Path) -> Check {
    let input = case_root.join("input.aurigabk");
    let data = case_root.join("restored");
    plain(&input, false)?;
    require(
        fs::read_dir(case_root).map_err(|_| "case-list")?.count() == 1,
        "nonempty-case",
    )?;
    let verified = verify_backup(&input).map_err(|_| "verify")?;
    let m = &verified.manifest;
    require(
        m.format_version == BACKUP_FORMAT_VERSION
            && m.control_schema_version == 9
            && m.excludes_transcript_db
            && !m.node_id.is_empty()
            && !m.identity_fingerprint.is_empty()
            && verified.payload_byte_len > 0
            && m.control_db_bytes == verified.payload_byte_len,
        "manifest",
    )?;

    // create_dir fails on every pre-existing target, including a link or an empty directory.
    fs::create_dir(&data).map_err(|_| "fresh-target")?;
    plain(&data, true)?;
    require(
        fs::read_dir(&data)
            .map_err(|_| "target-list")?
            .next()
            .is_none(),
        "nonempty-target",
    )?;
    let mut fixture_in = Cursor::new(format!("{RESTORE_CONFIRM_PHRASE}\n").into_bytes());
    let mut fixture_out = Vec::new();
    let result =
        restore_backup_with_terminal(&data, &input, true, &mut fixture_in, &mut fixture_out)
            .map_err(|_| "test-host-restore")?;
    require(
        result.mode == RestoreIdentityMode::CrossMachineRotated
            && !result.node_id.is_empty()
            && !result.identity_fingerprint.is_empty()
            && result.node_id != m.node_id
            && result.identity_fingerprint != m.identity_fingerprint
            && result.paired_devices_count == 0
            && result.pre_restore_backup_path.is_none()
            && !fixture_out.is_empty(),
        "rotation",
    )?;
    plain(&data.join("control.db"), false)?;
    for name in [
        "transcript.db",
        "transcript.db-wal",
        "blobs",
        "webview-profile",
    ] {
        require(!data.join(name).try_exists().map_err(|_| "scope")?, "scope")?;
    }
    let checked = verify_backup(&input).map_err(|_| "reverify")?;
    require(checked.manifest == *m, "bundle-modified")?;
    println!("OK cross-rotated");
    Ok(())
}

fn read_paste(case_root: &Path) -> Check {
    let data = case_root.join("restored");
    let blobs = data.join("blobs");
    plain(&data, true)?;
    plain(&blobs, true)?;
    let mut counts = [0_u8; 2];
    let mut seen = 0;
    for shard in fs::read_dir(&blobs).map_err(|_| "shard-list")? {
        let shard = shard.map_err(|_| "shard")?.path();
        plain(&shard, true)?;
        for file in fs::read_dir(&shard).map_err(|_| "blob-list")? {
            let file = file.map_err(|_| "blob")?.path();
            plain(&file, false)?;
            let id = file.file_name().and_then(|s| s.to_str()).ok_or("id")?;
            require(
                blob_file_path(&blobs, id).map_err(|_| "id")? == file
                    && fs::metadata(&file).map_err(|_| "blob-size")?.len() <= 1024
                    && seen < 3,
                "blob-path",
            )?;
            let expected = fs::read(&file).map_err(|_| "blob-read")?;
            let BlobReadOutcome::Found {
                status: 200,
                body,
                content_type,
                ..
            } = read_blob_range_from_dir(&blobs, id, None).map_err(|_| "full")?
            else {
                return Err("full-status");
            };
            require(body == expected && body.len() > 8, "full-body")?;
            match content_type.as_str() {
                "text/plain; charset=utf-8" => counts[0] += 1,
                "image/png" => counts[1] += 1,
                _ => return Err("mime"),
            }
            let BlobReadOutcome::Found {
                status: 206,
                body,
                content_range,
                ..
            } = read_blob_range_from_dir(&blobs, id, Some("bytes=1-7")).map_err(|_| "range")?
            else {
                return Err("range-status");
            };
            require(
                body.as_slice() == &expected[1..=7]
                    && content_range == Some(format!("bytes 1-7/{}", expected.len())),
                "range-body",
            )?;
            seen += 1;
        }
    }
    require(counts == [1, 2] && seen == 3, "coverage")?;
    println!("OK paste-read");
    Ok(())
}

fn run() -> Check {
    let root = env::current_dir().map_err(|_| "cwd")?;
    let parent = root.parent().ok_or("parent")?;
    let run_id = parent
        .file_name()
        .and_then(|v| v.to_str())
        .and_then(|s| s.strip_prefix("ivr-"))
        .ok_or("scope")?;
    require(
        run_id.len() == 32 && run_id.bytes().all(|b| b.is_ascii_hexdigit()),
        "scope",
    )?;
    for p in root.ancestors() {
        plain(p, true)?;
    }
    let temp = parent.join("tmp");
    plain(&temp, true)?;
    require(
        env::temp_dir().canonicalize().map_err(|_| "temp")?
            == temp.canonicalize().map_err(|_| "temp")?,
        "temp",
    )?;
    let args: Vec<_> = env::args().skip(1).collect();
    require(args.len() == 1, "arguments")?;
    match (root.file_name().and_then(|s| s.to_str()), args[0].as_str()) {
        (Some("seed" | "repeat" | "paste"), "restore-fixture") => restore(&root),
        (Some("paste"), "read-paste") => read_paste(&root),
        _ => Err("operation"),
    }
}

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|_| {}));
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(category) => {
            eprintln!("fixture:{category}");
            ExitCode::FAILURE
        }
    }
}

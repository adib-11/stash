use std::{env, fs};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key = env::var("STASH_UPDATER_PUBLIC_KEY")?;
    let mut args = env::args().skip(1);
    let version = args.next().ok_or("missing version")?;
    let files: Vec<_> = args.collect();
    if files.is_empty() {
        return Err("missing update files".into());
    }
    for file in files {
        stash_update_check::verify(
            &fs::read(&file)?,
            &key,
            &fs::read_to_string(format!("{file}.sig"))?,
            &file,
            &version,
        )?;
    }
    Ok(())
}

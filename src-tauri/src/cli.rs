//! Non-interactive entry point. CLI invocations never start GUI or enrichment workers.
use super::{backup, err, json, library, root, s, save, schema_version, Connection, R, V};
use rusqlite::OpenFlags;
use std::{
    io::{self, BufWriter, Write},
    path::Path,
    time::Duration,
};
mod scoped;

const HELP:&str="stash --cli list [LIMIT] | search QUERY [LIMIT] | health | add --write URL [TITLE [COLLECTION]] | export csv|markdown PATH | backup PATH.stash | grant|revoke --write COLLECTION | read COLLECTION QUERY | mcp COLLECTION | lock-volume --write (macOS) | library-location [--write {DIRECTORY|--default|--protected DIRECTORY}]";
enum Action<'a> {
    Search(&'a str, usize),
    Health,
    Add(&'a str, &'a str, &'a str),
    Export(&'a str, &'a Path),
    Grant(&'a str, bool),
    Read(&'a str, &'a str),
    Mcp(&'a str),
}

fn parse<'a>(args: &'a [&'a str]) -> Option<Action<'a>> {
    let limit = |args: &[&str]| match args {
        [] => Some(50),
        [n] => n.parse::<usize>().ok().filter(|n| (1..=500).contains(n)),
        _ => None,
    };
    Some(match args {
        ["list", rest @ ..] => Action::Search("", limit(rest)?),
        ["search", q, rest @ ..] if !q.trim().is_empty() => Action::Search(q, limit(rest)?),
        ["health"] => Action::Health,
        ["add", "--write", url, rest @ ..] if rest.len() <= 2 => Action::Add(
            url,
            rest.first().copied().unwrap_or_default(),
            rest.get(1).copied().unwrap_or_default(),
        ),
        ["export", format @ ("csv" | "markdown"), path] => Action::Export(format, Path::new(path)),
        ["backup", path] if path.ends_with(".stash") => Action::Export("backup", Path::new(path)),
        [op @ ("grant" | "revoke"), "--write", name] if !name.trim().is_empty() => {
            Action::Grant(name, *op == "grant")
        }
        ["read", name, q] if !name.trim().is_empty() => Action::Read(name, q),
        ["mcp", name] if !name.trim().is_empty() => Action::Mcp(name),
        _ => return None,
    })
}
pub(super) fn run() -> i32 {
    let args = std::env::args_os().skip(2).collect::<Vec<_>>();
    if let [command, rest @ ..] = args.as_slice() {
        #[cfg(target_os = "macos")]
        if command == "lock-volume" && matches!(rest, [flag] if flag == "--write") {
            return print_result(
                super::platform::lock_selected(None).map(|_| Some(json!({"locked":true}))),
            );
        }
        if command == "library-location" {
            let (change, protected) = match rest {
                [] => (None, false),
                [flag, path] if flag == "--write" => (Some(path.as_os_str()), false),
                [flag, mode, path] if flag == "--write" && mode == "--protected" => {
                    (Some(path.as_os_str()), true)
                }
                _ => return invalid_arguments(),
            };
            return print_result(super::platform::location_command(change, protected).map(Some));
        }
    }
    let words = args.iter().map(|a| a.to_str()).collect::<Option<Vec<_>>>();
    if matches!(words.as_deref(), Some(["--help"] | ["help"])) {
        println!("{}", json!({"usage":HELP}));
        return 0;
    }
    let Some(action) = words.as_deref().and_then(parse) else {
        return invalid_arguments();
    };
    print_result(
        super::platform::prepare_root()
            .and_then(|()| execute(&root().join("library.sqlite"), action)),
    )
}

fn invalid_arguments() -> i32 {
    eprintln!("{}", json!({"error":"Invalid arguments","usage":HELP}));
    2
}

fn print_result(result: R<Option<V>>) -> i32 {
    match result {
        Ok(Some(value)) => match writeln!(io::stdout().lock(), "{value}") {
            Ok(()) => 0,
            Err(_) => 1,
        },
        Ok(None) => 0,
        Err(error) => {
            eprintln!("{}", json!({"error":error}));
            1
        }
    }
}
fn execute(path: &Path, action: Action<'_>) -> R<Option<V>> {
    super::platform::check_library_mount()?;
    let flags = if matches!(action, Action::Add(..) | Action::Grant(..)) {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let mut c = Connection::open_with_flags(path, flags).map_err(err)?;
    super::platform::configure_library_connection(&c)?;
    library::register_search(&c)?;
    c.busy_timeout(Duration::from_secs(2)).map_err(err)?;
    if schema_version(&c)? < 5 {
        return Err("Open Stash to upgrade this library first".into());
    }
    Ok(Some(match action {
        Action::Search(query, limit) => library::cli_search(&c, query, limit)?,
        Action::Health => library::health(&c)?,
        Action::Add(url, title, collection) => {
            let tx = c
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(err)?;
            let saved = save(
                &tx,
                json!({"url":url,"title":title,"collection":collection}),
            )?;
            tx.commit().map_err(err)?;
            json!({"saved":saved})
        }
        Action::Export(format, path) => export(&c, format, path)?,
        Action::Grant(name, allow) => scoped::grant(&mut c, name, allow)?,
        Action::Read(name, q) => scoped::read(&c, name, q)?,
        Action::Mcp(name) => {
            scoped::serve(&c, name, io::stdin().lock(), io::stdout().lock())?;
            return Ok(None);
        }
    }))
}
fn export(c: &Connection, format: &str, path: &Path) -> R<V> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing directory")?).map_err(err)?;
    let mut out = BufWriter::new(tmp.as_file_mut());
    let count = if format == "backup" {
        backup::encode(c, &mut out, &|_, _| Ok(()))?
    } else {
        portable(c, format, &mut out)?
    };
    out.flush().map_err(err)?;
    drop(out);
    tmp.as_file().sync_all().map_err(err)?;
    tmp.persist_noclobber(path).map_err(err)?;
    Ok(json!({"path":path,"count":count}))
}
fn csv(value: &str) -> String {
    // Avoid interpreting imported titles and notes as spreadsheet formulae.
    let prefix = if value.trim_start().starts_with(['=', '+', '-', '@'])
        || value.starts_with(['\t', '\r', '\n'])
    {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}
fn label(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_punctuation() {
            out.push('\\')
        }
        out.push(if ch.is_whitespace() { ' ' } else { ch });
    }
    out
}
fn portable(c: &Connection, format: &str, out: &mut impl Write) -> R<usize> {
    const FIELDS: [&str; 5] = ["title", "url", "collection", "tags", "notes"];
    if format == "csv" {
        write!(out, "{}\r\n", FIELDS.join(",")).map_err(err)?
    }
    let mut st = c
        .prepare("SELECT data FROM links ORDER BY id DESC")
        .map_err(err)?;
    let mut rows = st.query([]).map_err(err)?;
    let mut count = 0;
    while let Some(row) = rows.next().map_err(err)? {
        let item: V = serde_json::from_str(row.get_ref(0).map_err(err)?.as_str().map_err(err)?)
            .map_err(err)?;
        if format == "csv" {
            write!(
                out,
                "{}\r\n",
                FIELDS.map(|key| csv(s(&item, key))).join(",")
            )
            .map_err(err)?;
        } else {
            let url = super::clean(s(&item, "url"))?;
            let title = s(&item, "title");
            let display = if title.is_empty() {
                url.as_str()
            } else {
                title
            };
            writeln!(out, "- [{}](<{}>)", label(display), url).map_err(err)?;
            for field in ["collection", "tags", "notes"] {
                let value = s(&item, field);
                if !value.is_empty() {
                    writeln!(out, "  - {field} — {}", label(value)).map_err(err)?
                }
            }
        }
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn seeded() -> Connection {
        let c = crate::init(Connection::open_in_memory().unwrap()).unwrap();
        for (url, collection) in [
            ("example.org", "Team"),
            ("example.com", "Team/Sub"),
            ("example.net", "Other"),
        ] {
            save(&c,json!({"title":"=বাংলা \"[β]\"","url":url,"collection":collection,"notes":"secret\ntext","tags":"tag, tag"})).unwrap();
        }
        c
    }
    #[test]
    fn offline_add_and_search() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("library.sqlite");
        assert!(execute(&path, Action::Health).is_err());
        assert!(!path.exists());
        drop(crate::init(Connection::open(&path).unwrap()).unwrap());
        assert!(parse(&["add", "example.org"]).is_none());
        assert!(parse(&["grant", "Team"]).is_none());
        assert!(parse(&["list", "501"]).is_none());
        let invoke = |args: &[&str]| execute(&path, parse(args).unwrap()).unwrap().unwrap();
        let args = [
            "add",
            "--write",
            "example.org",
            "Café \"book\"",
            "Shared links",
        ];
        assert_eq!(invoke(&args)["saved"], true);
        assert_eq!(invoke(&args)["saved"], false);
        assert_eq!(
            invoke(&["search", "cafe book"])["items"][0]["collection"],
            "Shared links"
        );
        assert_eq!(invoke(&["list"])["total"], 1);
        assert_eq!(invoke(&["health"])["previewBytes"], 0);
    }
    #[test]
    fn duration_filters_on_fresh_read_only_connections() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("library.sqlite");
        let c = crate::init(Connection::open(&path).unwrap()).unwrap();
        save(&c, json!({"url":"example.org/video"})).unwrap();
        save(&c, json!({"url":"example.org/article"})).unwrap();
        c.execute(
            "UPDATE links SET data=json_set(data,'$.facts',json_array('Duration 45 s')) WHERE id=1",
            [],
        )
        .unwrap();
        drop(c);
        let search = |query| execute(&path, Action::Search(query, 10)).unwrap().unwrap();
        let matches = search("duration:>30s");
        assert_eq!(matches["total"], 1);
        assert_eq!(matches["items"][0]["url"], "https://example.org/video");
        assert_eq!(search("duration:>1m")["total"], 0);
    }
    #[test]
    fn exports_are_portable_and_never_replace_files() {
        let c = seeded();
        let d = tempfile::tempdir().unwrap();
        for format in ["csv", "markdown", "backup"] {
            let path = d.path().join(format);
            assert_eq!(export(&c, format, &path).unwrap()["count"], 3);
            let bytes = fs::read(&path).unwrap();
            assert!(export(&c, format, &path).is_err());
            assert_eq!(bytes, fs::read(&path).unwrap());
            match format{
                "csv"=>assert!(String::from_utf8(bytes).unwrap().contains("\"'=বাংলা \"\"[β]\"\"\",\"https://example.org/\",\"Team\",\"tag, tag\",\"secret\ntext\"\r\n")),
                "markdown"=>assert!(String::from_utf8(bytes).unwrap().contains(r"\[β\]")),
                _=>assert!(bytes.starts_with(&[31,139]))
            }
        }
    }
    #[test]
    fn exact_grants_and_revocation() {
        let mut c = seeded();
        assert!(scoped::read(&c, "Team", "").is_err());
        scoped::grant(&mut c, "Team", true).unwrap();
        assert!(scoped::read(&c, "Team/Sub", "").is_err());
        let out = scoped::read(&c, "Team", "বাংলা example").unwrap();
        assert_eq!(out["items"].as_array().unwrap().len(), 1);
        assert_eq!(out["items"][0]["url"], "https://example.org/");
        assert!(!out.to_string().contains("secret"));
        assert_eq!(
            scoped::read(&c, "Team", "secret").unwrap()["items"],
            json!([])
        );
        c.execute("UPDATE links SET note='private'", []).unwrap();
        assert_eq!(scoped::read(&c, "Team", "").unwrap()["items"], json!([]));
        scoped::grant(&mut c, "Team", false).unwrap();
        assert!(scoped::read(&c, "Team", "").is_err());
    }
    #[test]
    fn stdio_rejects_writes_and_scope_overrides() {
        let mut c = seeded();
        scoped::grant(&mut c, "Team", true).unwrap();
        let input = r#"{"jsonrpc":"2.0","method":"initialize","id":0}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","method":"tools/call","params":{"name":"add","arguments":{"query":""}},"id":1}
{"jsonrpc":"2.0","method":"tools/call","params":{"name":"search","arguments":{"query":"","collection":"Other"}},"id":2}
{"jsonrpc":"2.0","method":"tools/call","params":{"name":"search","arguments":{"query":"example"}},"id":3}
"#;
        let mut out = Vec::new();
        scoped::serve(&c, "Team", input.as_bytes(), &mut out).unwrap();
        let values = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<V>(l).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(values.len(), 4);
        for value in &values[1..3] {
            assert_eq!(value["error"]["code"], -32602);
        }
        assert!(values[3].to_string().contains("example.org"));
        assert!(!values[3].to_string().contains("example.net"));
    }
    #[test]
    fn locked_library_fails_closed() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("library.sqlite");
        let c = crate::init(Connection::open(&path).unwrap()).unwrap();
        c.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert!(execute(&path, Action::Search("", 20)).is_err());
    }
}

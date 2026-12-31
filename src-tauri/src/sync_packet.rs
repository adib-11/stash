//! Offline validation only. No real library, provider, enrollment or persisted keys.
//! Pin the current scope and writer key independently of the incoming packet.
use age::pq::{Identity, Recipient};
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::io::Write;

const DOMAIN: &[u8] = b"stash/offline-journal/v1\0";
const LIMIT: usize = 1024 * 1024;

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
#[serde(deny_unknown_fields)]
struct Batch {
    library: String,
    collection: String,
    epoch: u64,
    writer: String,
    events: Vec<serde_json::Value>,
}

fn seal(batch: &Batch, signer: &Ed25519KeyPair, recipients: &[Recipient]) -> Vec<u8> {
    let mut signed = DOMAIN.to_vec();
    serde_json::to_writer(&mut signed, batch).unwrap();
    let signature = signer.sign(&signed);
    signed.extend_from_slice(signature.as_ref());

    let encryptor =
        age::Encryptor::with_recipients(recipients.iter().map(|key| key as &dyn age::Recipient))
            .unwrap();
    let mut packet = vec![];
    let mut stream = encryptor.wrap_output(&mut packet).unwrap();
    stream.write_all(&signed).unwrap();
    stream.finish().unwrap();
    packet
}

// Return only authenticated events. Event validation and revision deduplication
// are separate steps exercised by tests/sync.mjs.
fn receive(
    packet: &[u8],
    reader: &Identity,
    writer_key: &[u8],
    expected: (&str, &str, u64, &str),
) -> Option<Vec<serde_json::Value>> {
    if packet.len() > LIMIT {
        return None;
    }
    let bytes = age::decrypt(reader, packet).ok()?;
    let (message, signature) = bytes.split_at(bytes.len().checked_sub(64)?);
    UnparsedPublicKey::new(&ED25519, writer_key)
        .verify(message, signature)
        .ok()?;
    let batch: Batch = serde_json::from_slice(message.strip_prefix(DOMAIN)?).ok()?;
    let scope = (
        batch.library.as_str(),
        batch.collection.as_str(),
        batch.epoch,
        batch.writer.as_str(),
    );
    (scope == expected).then_some(batch.events)
}

fn writer() -> Ed25519KeyPair {
    let key = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap()
}

fn sample() -> Batch {
    Batch {
        library: "sample-library".into(),
        collection: "field-notes".into(),
        epoch: 1,
        writer: "desktop".into(),
        events: vec![serde_json::json!({
            "version": 1, "id": "desktop:2", "url": "https://example.test/story",
            "kind": "note", "value": "read tomorrow", "deletes": []
        })],
    }
}

#[test]
fn incremental_batch_requires_matching_membership_and_verified_author() {
    let desktop = writer();
    let phone = Identity::generate();
    let batch = sample();
    let packet = seal(&batch, &desktop, &[phone.to_public()]);
    let current = ("sample-library", "field-notes", 1, "desktop");
    let read = |data: &[u8], scope| receive(data, &phone, desktop.public_key().as_ref(), scope);
    assert_eq!(read(&packet, current), Some(batch.events.clone()));
    for field in [
        "sample-library",
        "field-notes",
        "desktop",
        "example.test",
        "read tomorrow",
    ] {
        assert!(!packet.windows(field.len()).any(|w| w == field.as_bytes()));
    }
    for scope in [
        ("different", "field-notes", 1, "desktop"),
        ("sample-library", "local-only", 1, "desktop"),
        ("sample-library", "field-notes", 2, "desktop"),
        ("sample-library", "field-notes", 1, "other"),
    ] {
        assert!(read(&packet, scope).is_none());
    }
    let other = seal(&batch, &writer(), &[phone.to_public()]);
    assert!(read(&other, current).is_none());
    for length in [0, packet.len() / 2, packet.len() - 1] {
        assert!(read(&packet[..length], current).is_none());
    }
    assert!(read(&vec![0; LIMIT + 1], current).is_none());
}

#[test]
fn removal_excludes_lost_device_from_future_batches_only() {
    let desktop = writer();
    let lost = Identity::generate();
    let retained = Identity::generate();
    let mut batch = sample();
    let old = seal(&batch, &desktop, &[lost.to_public(), retained.to_public()]);
    batch.epoch += 1;
    batch.events[0]["id"] = "desktop:3".into();
    batch.events[0]["value"] = "new note".into();
    let new = seal(&batch, &desktop, &[retained.to_public()]);
    let read = |data: &[u8], identity: &Identity, epoch| {
        receive(
            data,
            identity,
            desktop.public_key().as_ref(),
            ("sample-library", "field-notes", epoch, "desktop"),
        )
    };
    assert!(read(&old, &lost, 1).is_some());
    assert!(read(&old, &retained, 2).is_none());
    assert!(read(&new, &lost, 2).is_none());
    assert_eq!(read(&new, &retained, 2), Some(batch.events));
}

#[test]
fn recovery_keeps_the_last_good_copy_until_a_complete_batch_is_verified() {
    let desktop = writer();
    let recovery = Identity::generate();
    let dir = tempfile::tempdir().unwrap();
    let active = dir.path().join("active");
    let previous = dir.path().join("previous");
    let batch = sample();
    let first = seal(&batch, &desktop, &[recovery.to_public()]);
    std::fs::write(&active, &first).unwrap();
    let mut update = batch.clone();
    update.events.push(serde_json::json!({
        "version": 1, "id": "desktop:3", "url": "https://example.test/story",
        "kind": "delete", "value": "", "deletes": []
    }));
    let next = seal(&update, &desktop, &[recovery.to_public()]);
    let load = |path: &std::path::Path| {
        receive(
            &std::fs::read(path).unwrap(),
            &recovery,
            desktop.public_key().as_ref(),
            ("sample-library", "field-notes", 1, "desktop"),
        )
    };
    let install = |data: &[u8]| {
        let mut stage = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        stage.write_all(data).unwrap();
        stage.as_file().sync_all().unwrap();
        if load(stage.path()).is_none() {
            return false;
        }
        std::fs::copy(&active, &previous).unwrap();
        stage.persist(&active).unwrap();
        true
    };
    assert!(!install(&next[..next.len() / 2]));
    assert_eq!(load(&active), Some(batch.events.clone()));
    assert!(install(&next));
    assert_eq!(load(&previous), Some(batch.events));
    assert_eq!(load(&active), Some(update.events));
}

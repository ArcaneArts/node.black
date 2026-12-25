//! Logs of any length: a part of them, words in them, and the same if they are
//! packed.

use flate2::{Compression, write::GzEncoder};
use nbk_driver::*;
use nbk_driver_test::Rig;
use nbk_files::Files;
use std::io::Write;
use std::sync::Arc;
use tokio::io::AsyncReadExt;

fn log(lines: usize) -> String {
    let line = |n: usize| {
        format!(
            "2026-12-25 14:03:{:02} INFO tide {n}, {:x}\n",
            n % 60,
            n * 7919
        )
    };
    (0..lines).map(line).collect()
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut out = GzEncoder::new(Vec::new(), Compression::fast());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

struct Stage {
    rig: Rig,
    files: Files,
    name: &'static str,
}

impl Stage {
    async fn with(name: &'static str, bytes: &[u8]) -> Self {
        let rig = Rig::create(Arc::new(Files::default()), "file", Value::Null).await;
        let stage = Self {
            rig: rig.unwrap(),
            files: Files::default(),
            name,
        };
        stage.write(bytes).await;
        stage
    }

    async fn write(&self, bytes: &[u8]) {
        let cx = self.rig.cx("sam", Level::Write);
        let blob = cx.put_blob("", bytes.to_vec()).await.unwrap();
        let wrote = Outcome::default().change(Change::Contents(blob));
        self.rig.save_for_test(&cx, wrote).await.unwrap();
    }

    fn cx(&self) -> Cx {
        let mut cx = self.rig.cx("sam", Level::Read);
        cx.node.name = self.name.into();
        cx
    }

    async fn part(&self, at: &str, from: u64, most: u64) -> Result<Vec<u8>> {
        let body = self.files.read_from(&self.cx(), at, from).await?;
        let mut out = Vec::new();
        let read = body.from.take(most).read_to_end(&mut out).await;
        read.map_err(|e| Error::broken(e.to_string()))?;
        Ok(out)
    }

    async fn ask(&self, at: &str) -> Value {
        serde_json::from_slice(&self.part(at, 0, u64::MAX).await.unwrap()).unwrap()
    }

    /// Goes through all of it, as the screen does.
    async fn all(&self) -> Value {
        loop {
            let about = self.ask("log.json").await;
            if about["done"] == json!(true) {
                return about;
            }
        }
    }
}

#[tokio::test]
async fn any_part_of_a_packed_log_can_be_read() {
    let text = log(300_000);
    let packed = gzip(text.as_bytes());
    let stage = Stage::with("tide.log.gz", &packed).await;
    let about = stage.all().await;
    let long = packed.len();
    let expected = json!({ "bytes": text.len(), "done": true, "wrong": null, "packed": { "read": long, "of": long } });
    assert_eq!(about, expected);
    let inside = "inside/tide.log";
    for from in [
        0,
        1,
        4_200_000,
        9_999_999,
        text.len() - 10,
        text.len(),
        text.len() + 5,
    ] {
        let part = stage.part(inside, from as u64, 5000).await.unwrap();
        let from = from.min(text.len());
        assert!(
            part == text.as_bytes()[from..(from + 5000).min(text.len())],
            "{from}"
        );
    }
    let whole = stage.part(inside, 0, u64::MAX).await.unwrap();
    assert!(whole == text.as_bytes());

    // It is listed under its name, and the other forms of it are still there.
    let listed = stage
        .files
        .list(&stage.cx(), "inside", None, 10)
        .await
        .unwrap();
    assert_eq!((listed.len(), listed[0].path.as_str()), (1, inside));
    assert_eq!(listed[0].bytes, Some(text.len() as u64));
    let about = stage.ask("inside/tide.log/about.json").await;
    assert_eq!(about["kind"]["group"], "log");
    assert!(stage.part("inside/other.log", 0, 1).await.is_err());

    // Once it is another file, nothing of the old one is left.
    stage.write(&gzip(b"a new one\n")).await;
    assert_eq!(stage.all().await["bytes"], 10);
    assert_eq!(stage.part(inside, 2, 99).await.unwrap(), b"new one\n");
}

#[tokio::test]
async fn words_are_found_in_every_line_stored_or_packed() {
    let text = log(100_000);
    let zip = gzip(text.as_bytes());
    let expected: Vec<usize> = text.match_indices("tide 77").map(|(at, _)| at).collect();
    for (name, bytes) in [("tide.log", text.as_bytes()), ("tide.log.gz", &zip)] {
        let stage = Stage::with(name, bytes).await;
        assert_eq!(stage.all().await["bytes"], text.len());
        // In parts, as a screen does it to show how far it is.
        let mut hits: Vec<usize> = Vec::new();
        for from in (0..text.len()).step_by(1_000_003) {
            let to = from + 1_000_003;
            let mut at = from;
            while at < to {
                let found = stage.ask(&format!("log/find/{at}/{to}/TIDE 77")).await;
                hits.extend(
                    found["hits"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|h| h.as_u64().unwrap() as usize),
                );
                let looked = found["looked"].as_u64().unwrap() as usize;
                assert!(looked > at, "{name} stays at {at}");
                at = looked;
            }
        }
        assert_eq!(hits, expected, "{name}");
        let none = stage.ask("log/find-exact/0/99999999/TIDE 77").await;
        assert_eq!(none["hits"], json!([]));
        let found = stage.ask("log/lines/0/99999999/tide 99999,").await;
        let line = text.lines().last().unwrap();
        assert_eq!(found["lines"][0]["text"], line);
        assert_eq!(found["lines"][0]["at"], text.len() - line.len() - 1);
    }
}

#[tokio::test]
async fn a_packed_log_that_stops_halfway_shows_what_it_has() {
    let text = log(200_000);
    let packed = gzip(text.as_bytes());
    let stage = Stage::with("tide.log.gz", &packed[..packed.len() / 2]).await;
    let about = stage.all().await;
    assert_eq!(about["wrong"], "it stops halfway");
    let reached = about["bytes"].as_u64().unwrap();
    let end = stage
        .part("inside/tide.log", reached - 100, 100)
        .await
        .unwrap();
    assert!(end == text.as_bytes()[reached as usize - 100..reached as usize]);
    // Whoever reads to the end hears that it is not the real one.
    assert!(stage.part("inside/tide.log", 0, u64::MAX).await.is_err());
}

#[tokio::test]
async fn zeros_that_pack_well_take_no_room() {
    // 600 MB that are 600 KB, twice as much as one step gives.
    let mut packed = GzEncoder::new(Vec::new(), Compression::best());
    let zeros = vec![0; 1 << 20];
    for _ in 0..600 {
        packed.write_all(&zeros).unwrap();
    }
    let stage = Stage::with("zeros.log.gz", &packed.finish().unwrap()).await;
    let first = stage.ask("log.json").await;
    assert_eq!(first["done"], false, "{first}");
    assert_eq!(stage.all().await["bytes"], 600 << 20);
    let part = stage.part("inside/zeros.log", 599 << 20, 10).await.unwrap();
    assert_eq!(part, [0; 10]);
}

#[tokio::test]
async fn a_tar_that_is_packed_is_an_archive_and_an_empty_file_is_no_log() {
    let mut tar = vec![0_u8; 2048];
    tar[..5].copy_from_slice(b"a.log");
    tar[124..135].copy_from_slice(b"00000000002");
    tar[148..156].fill(b' ');
    tar[156] = b'0';
    let sum: u32 = tar[..512].iter().map(|b| u32::from(*b)).sum();
    tar[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    tar[512..514].copy_from_slice(b"ok");
    let stage = Stage::with("all.tar.gz", &gzip(&tar)).await;
    assert_eq!(stage.part("inside/a.log", 0, 9).await.unwrap(), b"ok");
    let found = stage.ask("inside/a.log/log/find/0/99/K").await;
    assert_eq!(found["hits"], json!([1]));
    assert_eq!(stage.ask("inside/a.log/log.json").await["bytes"], 2);

    let empty = Stage::with("empty.log", b"").await;
    assert_eq!(empty.ask("log.json").await["bytes"], 0);
    assert_eq!(empty.ask("log/find/0/9/x").await["hits"], json!([]));
}

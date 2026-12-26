//! A server for each protocol on this computer, to connect to by hand:
//!
//! ```sh
//! cargo run -p nbk-mount --features stand-in --example servers
//! ```
//!
//! It says how to connect to each, in the words of the form. Everything is in
//! memory. Stop it, and those folders are on a server that is gone.
//!
//! What S3 is like can change while it runs. Type `slow`, `busy` (every fourth question
//! goes wrong), `full`, or `fine`.

use nbk_mount::stand_in::*;
use std::io::BufRead;
use std::time::Duration;

const FILES: &[(&str, &str)] = &[
    (
        "read me.txt",
        "Everything in here is gone when the server stops.\n",
    ),
    (
        "plans/spring.md",
        "# Spring\n\n- Paint the slip\n- Find the blue gloves\n",
    ),
    ("plans/numbers.csv", "month,boats\nApril,3\nMay,5\n"),
    ("letters/2024/to the harbor office.txt", "Dear all,\n"),
];

/// Listens to whoever started this, for as long as they say something.
fn moods(bucket: &Bucket) {
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let mut now = bucket.now();
        let size = now.size();
        match line.trim() {
            "slow" => (now.delay, now.speed) = (Duration::from_millis(400), 2 << 20),
            "busy" => now.trips = 4,
            "full" => now.room = Some(size),
            "fine" => {
                (now.delay, now.speed, now.trips) = (Duration::ZERO, 0, 0);
                now.room = None;
            }
            _ => continue,
        }
        println!("S3 is {} now, with {size} bytes in it", line.trim());
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let bucket = Bucket::new(FILES);
    bucket.now().keeps = true;
    let ports: Vec<u16> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let port = |n: usize| ports.first().map_or(0, |first| first + n as u16);
    let s3 = s3_at(bucket.clone(), port(0)).await?;
    std::thread::spawn(move || moods(&bucket));
    let dav = dav_at(Disk::new(FILES), port(1)).await?;
    let (sftp, key) = sftp_at(Disk::new(FILES), None, port(2)).await?;
    let ftp = ftp_at(Disk::new(FILES), None, port(3)).await?;
    println!("Name {USER}, password {PASSWORD}\n");
    println!("S3      http://{}  bucket {NAME}", s3.at);
    println!("WebDAV  http://{}/{BASE}", dav.at);
    println!("SFTP    {}  its key is {key}", sftp.at);
    println!("FTP     {}", ftp.at);
    println!("\nThey are on this computer, so an Admin has to allow 127.0.0.1 first.");
    std::future::pending().await
}

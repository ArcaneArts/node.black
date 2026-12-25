//! A server for each protocol on this computer, to connect to by hand:
//!
//! ```sh
//! cargo run -p nbk-elsewhere --features stand-in --example servers
//! ```
//!
//! It says how to connect to each, in the words of the form. Everything is in
//! memory. Stop it, and those folders are on a server that is gone.

use nbk_elsewhere::stand_in::*;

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

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let bucket = Bucket::new(FILES);
    bucket.now().keeps = true;
    let ports: Vec<u16> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let port = |n: usize| ports.first().map_or(0, |first| first + n as u16);
    let s3 = s3_at(bucket, port(0)).await?;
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

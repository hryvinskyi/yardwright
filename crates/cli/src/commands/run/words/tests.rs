//! What is refused on this machine before the server hears anything of it.

use std::fs::{self, File};
use std::path::PathBuf;

use yw_domain::item::AttachedFile;
use yw_domain::run::words::WordPictures;
use yw_fake_endpoints::{FakeHttp, HttpAnswer};

use super::*;
use crate::output::Printer;

const SHOT: &[u8] = b"\x89PNG\r\n\x1a\n\xff\0";

#[tokio::test]
async fn the_server_hears_nothing_until_every_file_is_seen_to_be_a_picture_it_could_take() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let server = FakeHttp::start(HttpAnswer::new(503, "{}")).unwrap();
    let config = format!("server = \"{}\"\nproject = \"acme\"\n", server.url());
    fs::write(at(".yw.toml"), config).unwrap();
    let env = [
        ("YW_TOKEN", "a".repeat(64)),
        ("YW_CONFIG_DIR", at("config").display().to_string()),
        ("YW_STATE_DIR", at("state").display().to_string()),
    ];
    let ctx = Context::new(
        env.map(|(name, value)| (name.to_owned(), value)).into(),
        dir.path().to_owned(),
        Printer::new(false, false),
        ClientOptions::default(),
    );
    let run = RunKey::parse("r-0123456789ab").unwrap();
    let shot = at("shot.png");
    fs::write(&shot, SHOT).unwrap();
    fs::write(at("notes.png"), "The total is off.").unwrap();
    fs::create_dir(at("shots")).unwrap();
    let large = File::create(at("large.png")).unwrap();
    large.set_len(AttachedFile::MOST_BYTES + 1).unwrap();

    let not_a_picture = format!(
        "{} is not a PNG, JPEG, GIF or WebP picture, whatever its name says.",
        at("notes.png").display()
    );
    let most = "What is said to a run takes up to 10 pictures";
    let shots = |count: usize| vec![shot.clone(); count];
    for (last, before, code, says) in [
        ("notes.png", 1, "not_a_picture", not_a_picture.as_str()),
        ("shots", 1, "not_a_file", "shots is not a file"),
        ("large.png", 1, "file_too_large", "large.png is 10 MB"),
        ("shot.png", WordPictures::MOST, "too_many_pictures", most),
    ] {
        let pictures: Vec<PathBuf> = [shots(before), vec![at(last)]].concat();
        let telling = Telling::Say(ToSay {
            words: "Put it there.",
            pictures: &pictures,
            instead: false,
            wish: None,
        });
        let refused = tell(&run, &telling, &ctx).await.unwrap_err();
        assert_eq!(refused.code, code, "{}", refused.message);
        assert!(refused.message.contains(says), "{}", refused.message);
        assert_eq!(server.requests().len(), 0, "{code}");
    }

    let telling = Telling::Say(ToSay {
        words: "Put it there.",
        pictures: &shots(WordPictures::MOST),
        instead: false,
        wish: None,
    });
    tell(&run, &telling, &ctx).await.unwrap_err();
    assert_ne!(server.requests().len(), 0, "as many as may go are sent");
}

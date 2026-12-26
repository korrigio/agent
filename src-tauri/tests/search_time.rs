//! How long a search takes. It is alone in its program, because `cargo test` runs one program after the other: beside tests that
//! convert documents and run Python, the time would say more about them.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use korrigio_agent::agent::{self, Agent, Commons, Limits};
use korrigio_agent::ai::Ai;
use korrigio_agent::calendar::Calendar;
use korrigio_agent::files::FileService;
use korrigio_agent::key_store::SystemKeyStore;
use korrigio_agent::official::Official;
use korrigio_agent::pages::Pages;
use korrigio_agent::workspace::Workspace;

/// Only for searching: nothing here asks a service or starts a program.
fn new_agent(data: &Path) -> Arc<Agent> {
    let unused = Path::new("unused");
    let keys = Arc::new(SystemKeyStore {
        app: "unused".into(),
    });
    Arc::new(Agent {
        ai: Arc::new(Ai::new(keys.clone())),
        files: Arc::new(FileService::new(data.into())),
        workspace: Workspace::new(unused, unused, unused),
        pages: Pages::new(unused, unused, None, &data.join("pages")),
        commons: Commons::default(),
        calendar: Calendar::new(data.into(), keys),
        official: Official::default(),
        data: data.into(),
        limits: Limits::default(),
        state: agent::State::default(),
    })
}

/// Also what was said before there was a search. A chat has twenty messages of each side here, each of a thousand signs.
#[tokio::test]
async fn searches_a_thousand_long_chats_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let agent = new_agent(folder.path());
    agent.search("nichts".into()).await.unwrap();
    drop(agent);
    let database = rusqlite::Connection::open(folder.path().join("chats.db")).unwrap();
    database
        .execute_batch(
    r#"DROP TABLE curricula_in_use; DROP TABLE curriculum_pages; DROP TABLE curricula; DROP TABLE class_details;
       DROP TABLE templates; DROP TABLE said;
       PRAGMA user_version = 6;
       BEGIN;
       CREATE TEMP TABLE n AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1000) SELECT i FROM n;
       INSERT INTO chats (key, web_search, name, at, choice)
           SELECT '00000000-0000-4000-8000-' || printf('%012d', i), 1, 'Chat ' || i, i, '{"model":"astra","effort":"balanced"}' FROM n;
       INSERT INTO steps (chat, item, in_context)
           SELECT chats.id, json_object('kind', iif(i % 2, 'teacher', 'agent'), 'sources', json('[]'),
               'search_suggestions', NULL, 'text', replace(printf('%.50c', 'x'), 'x', 'Die Schüler üben Terme. ') || 'Nadel' || chats.id || 'n' || i), 0
           FROM chats JOIN n ON i <= 40;
       COMMIT;"#,
        )
        .unwrap();
    drop(database);

    let agent = new_agent(folder.path());
    let found = async |words: &str| {
        let found = agent.search(words.into()).await.unwrap().into_iter();
        found.map(|found| found.chat).collect::<Vec<_>>()
    };
    // The first search opens the chats.
    assert_eq!(found("nadel77n40").await, [77]);
    // One word is in a message of the teacher. The other one is everywhere, and then no more chats are shown than anybody
    // reads, the newest first.
    let newest: Vec<u32> = (951..=1000).rev().collect();
    for (words, expected) in [("schüler nadel500n3", vec![500]), ("schüler", newest)] {
        let mut times = Vec::new();
        for _ in 0..5 {
            let begun = Instant::now();
            assert_eq!(found(words).await, expected);
            times.push(begun.elapsed());
        }
        times.sort();
        assert!(times[2] < Duration::from_millis(500), "{words}: {times:?}");
    }
}

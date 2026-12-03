//! Downloads a player's recent games as PGN text from Lichess or chess.com.
//! Both APIs are public: no account or API key needed.
//!
//! The URL building and the reading of answers are pure functions, so the
//! browser version can do the same with `fetch`; only `get` does the network.

#[cfg(feature = "native")]
use std::time::Duration;

use serde::Deserialize;

use crate::game::BoxError;

/// chess.com asks API clients to identify themselves; this is a generic name.
#[cfg(feature = "native")]
const USER_AGENT: &str = "chess-analyzer (open source game review tool)";
/// A stalled server must not hang the request forever.
#[cfg(feature = "native")]
const TIMEOUT: Duration = Duration::from_secs(20);
/// Longer than any real username on both sites.
const MAX_USERNAME: usize = 50;
/// Every chess.com archive URL we fetch must start with this.
const CHESSCOM_PLAYERS: &str = "https://api.chess.com/pub/player/";

#[cfg(feature = "native")]
/// Latest `max` games of a Lichess user, newest first, as one PGN text.
pub fn lichess(user: &str, max: usize) -> Result<String, BoxError> {
    get(&agent(), &lichess_url(user, max)?)
}

#[cfg(feature = "native")]
/// Latest `max` games of a chess.com user, newest first, as one PGN text.
pub fn chesscom(user: &str, max: usize) -> Result<String, BoxError> {
    let agent = agent(); // one agent: its connection is reused for every month
    let months = chesscom_months(&get(&agent, &chesscom_archives_url(user, max)?)?)?;
    let mut pgns = Vec::new();
    for month_url in months {
        pgns.extend(chesscom_month_pgns(&get(&agent, &month_url)?)?);
        if pgns.len() >= max {
            break;
        }
    }
    pgns.truncate(max);
    Ok(pgns.join("\n\n"))
}

pub fn lichess_url(user: &str, max: usize) -> Result<String, BoxError> {
    check_request(user, max)?;
    Ok(format!(
        "https://lichess.org/api/games/user/{user}?max={max}"
    ))
}

pub fn chesscom_archives_url(user: &str, max: usize) -> Result<String, BoxError> {
    check_request(user, max)?;
    let user = user.to_lowercase();
    Ok(format!("{CHESSCOM_PLAYERS}{user}/games/archives"))
}

/// Monthly archive URLs from `GET .../games/archives`, newest month first.
/// Refuses any URL outside chess.com's player API.
pub fn chesscom_months(archives_json: &str) -> Result<Vec<String>, BoxError> {
    let archives: Archives = serde_json::from_str(archives_json)?;
    archives
        .archives
        .into_iter()
        .rev()
        .map(|url| {
            if url.starts_with(CHESSCOM_PLAYERS) {
                Ok(url)
            } else {
                Err(format!("unexpected archive URL: {url}").into())
            }
        })
        .collect()
}

/// PGNs of the standard chess games in one monthly archive, newest first.
pub fn chesscom_month_pgns(month_json: &str) -> Result<Vec<String>, BoxError> {
    let month: Month = serde_json::from_str(month_json)?;
    Ok(month
        .games
        .into_iter()
        .rev()
        .filter(|game| game.rules == "chess")
        .filter_map(|game| game.pgn)
        .collect())
}

/// Usernames go inside URLs, so allow only letters, digits, `_` and `-`.
fn check_request(user: &str, max: usize) -> Result<(), BoxError> {
    let ok = !user.is_empty()
        && user.len() <= MAX_USERNAME
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !ok {
        return Err(format!("invalid username: {user:?}").into());
    }
    if max == 0 {
        return Err("ask for at least one game".into());
    }
    Ok(())
}

#[cfg(feature = "native")]
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .build()
        .into()
}

#[cfg(feature = "native")]
fn get(agent: &ureq::Agent, url: &str) -> Result<String, BoxError> {
    Ok(agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()?
        .body_mut()
        .read_to_string()?)
}

/// `GET /pub/player/{user}/games/archives` → list of monthly archive URLs.
#[derive(Deserialize)]
struct Archives {
    archives: Vec<String>,
}

/// One monthly archive. Some games (e.g. variants) have no PGN.
#[derive(Deserialize)]
struct Month {
    #[serde(default)]
    games: Vec<MonthGame>,
}

#[derive(Deserialize)]
struct MonthGame {
    pgn: Option<String>,
    #[serde(default)]
    rules: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_that_could_bend_the_url_are_refused() {
        let longest = "a".repeat(MAX_USERNAME);
        for good in ["Hikaru", "some_user-99", "x", longest.as_str()] {
            assert!(lichess_url(good, 5).is_ok(), "{good}");
        }
        let too_long = "a".repeat(MAX_USERNAME + 1);
        for bad in [
            "",
            "a/../b",
            "x?max=999",
            "ñandú",
            "a b",
            "a%2F",
            too_long.as_str(),
        ] {
            let err = lichess_url(bad, 5).unwrap_err().to_string();
            assert_eq!(err, format!("invalid username: {bad:?}"));
            assert!(chesscom_archives_url(bad, 5).is_err(), "{bad}");
        }
    }

    #[test]
    fn urls_are_built_exactly() {
        assert_eq!(
            lichess_url("DrNykterstein", 20).unwrap(),
            "https://lichess.org/api/games/user/DrNykterstein?max=20"
        );
        // chess.com wants lowercase names.
        assert_eq!(
            chesscom_archives_url("Hikaru", 20).unwrap(),
            "https://api.chess.com/pub/player/hikaru/games/archives"
        );
    }

    #[test]
    fn asking_for_zero_games_is_an_error() {
        let err = lichess_url("Hikaru", 0).unwrap_err().to_string();
        assert_eq!(err, "ask for at least one game");
        assert!(chesscom_archives_url("Hikaru", 0).is_err());
    }

    #[test]
    fn months_are_newest_first_and_stay_on_chess_com() {
        let json = r#"{"archives": [
            "https://api.chess.com/pub/player/hikaru/games/2024/01",
            "https://api.chess.com/pub/player/hikaru/games/2024/02"
        ]}"#;
        assert_eq!(
            chesscom_months(json).unwrap(),
            [
                "https://api.chess.com/pub/player/hikaru/games/2024/02",
                "https://api.chess.com/pub/player/hikaru/games/2024/01"
            ]
        );
        for evil in [
            "http://api.chess.com/pub/player/hikaru/games/2024/01",
            "https://evil.example/pub/player/x",
            "https://api.chess.com.evil.example/pub/player/x",
            "file:///etc/passwd",
        ] {
            let json = format!(r#"{{"archives": ["{evil}"]}}"#);
            let err = chesscom_months(&json).unwrap_err().to_string();
            assert_eq!(err, format!("unexpected archive URL: {evil}"));
        }
        assert!(chesscom_months("{}").is_err());
        assert!(chesscom_months("not json").is_err());
    }

    #[test]
    fn month_keeps_standard_games_newest_first() {
        let json = r#"{"games": [
            {"pgn": "old", "rules": "chess"},
            {"pgn": "960", "rules": "chess960"},
            {"rules": "chess"},
            {"pgn": "new", "rules": "chess"},
            {"pgn": "no rules field"}
        ]}"#;
        assert_eq!(chesscom_month_pgns(json).unwrap(), ["new", "old"]);
        // A month without a games list is empty, not an error.
        assert!(chesscom_month_pgns("{}").unwrap().is_empty());
        assert!(chesscom_month_pgns("42").is_err());
    }

    /// Hits the real APIs: `cargo test -- --ignored`.
    #[test]
    #[ignore = "needs the internet"]
    fn downloads_real_games() {
        for pgn in [lichess("DrNykterstein", 2), chesscom("hikaru", 2)] {
            let games = crate::game::parse_pgn(&pgn.unwrap()).unwrap();
            assert_eq!(games.len(), 2);
            assert!(!games[0].plies.is_empty());
        }
    }
}

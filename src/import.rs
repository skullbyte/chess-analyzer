//! Downloads a player's recent games as PGN text from Lichess or chess.com.
//! Both APIs are public: no account or API key needed.

use std::time::Duration;

use serde::Deserialize;

use crate::game::BoxError;

/// chess.com asks API clients to identify themselves; this is a generic name.
const USER_AGENT: &str = "chess-analyzer (open source game review tool)";

/// Latest `max` games of a Lichess user, newest first, as one PGN text.
pub fn lichess(user: &str, max: usize) -> Result<String, BoxError> {
    check_username(user)?;
    let url = format!("https://lichess.org/api/games/user/{user}?max={max}");
    get(&url)
}

/// Latest `max` games of a chess.com user, newest first, as one PGN text.
pub fn chesscom(user: &str, max: usize) -> Result<String, BoxError> {
    check_username(user)?;
    let user = user.to_lowercase();
    let archives: Archives = serde_json::from_str(&get(&format!(
        "https://api.chess.com/pub/player/{user}/games/archives"
    ))?)?;
    // Archives are monthly and oldest first: walk back from the newest month.
    let mut pgns = Vec::new();
    for month_url in archives.archives.iter().rev() {
        let month: Month = serde_json::from_str(&get(month_url)?)?;
        pgns.extend(month.newest_pgns());
        if pgns.len() >= max {
            break;
        }
    }
    pgns.truncate(max);
    Ok(pgns.join("\n\n"))
}

/// Usernames go inside URLs, so allow only letters, digits, `_` and `-`.
fn check_username(user: &str) -> Result<(), BoxError> {
    let ok = !user.is_empty()
        && user.len() <= 50
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if ok {
        Ok(())
    } else {
        Err(format!("invalid username: {user:?}").into())
    }
}

fn get(url: &str) -> Result<String, BoxError> {
    // A stalled server must not hang the request forever.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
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
    games: Vec<MonthGame>,
}

#[derive(Deserialize)]
struct MonthGame {
    pgn: Option<String>,
    #[serde(default)]
    rules: String,
}

impl Month {
    /// PGNs of standard chess games in this month, newest first.
    fn newest_pgns(self) -> Vec<String> {
        self.games
            .into_iter()
            .rev()
            .filter(|game| game.rules == "chess")
            .filter_map(|game| game.pgn)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_check_blocks_url_tricks() {
        assert!(check_username("Hikaru").is_ok());
        assert!(check_username("some_user-99").is_ok());
        assert!(check_username("").is_err());
        assert!(check_username("a/../b").is_err());
        assert!(check_username("x?max=999").is_err());
    }

    #[test]
    fn month_keeps_standard_games_newest_first() {
        let json = r#"{"games": [
            {"pgn": "old", "rules": "chess"},
            {"pgn": "960", "rules": "chess960"},
            {"rules": "chess"},
            {"pgn": "new", "rules": "chess"}
        ]}"#;
        let month: Month = serde_json::from_str(json).unwrap();
        assert_eq!(month.newest_pgns(), vec!["new", "old"]);
    }

    /// Hits the real APIs: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn downloads_real_games() {
        for pgn in [lichess("DrNykterstein", 2), chesscom("hikaru", 2)] {
            let games = crate::game::parse_pgn(&pgn.unwrap()).unwrap();
            assert_eq!(games.len(), 2);
            assert!(!games[0].plies.is_empty());
        }
    }
}

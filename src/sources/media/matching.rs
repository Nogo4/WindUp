//! Telling which listed sessions are the ones already known. Windows hands out new COM objects
//! each time the list changes, so the application id is the only thing to go by.

use crate::model::MediaSessionId;

#[derive(Debug, Default, PartialEq)]
pub struct Matching {
    /// A known session and the index of the listed one it still is.
    pub kept: Vec<(MediaSessionId, usize)>,
    pub ended: Vec<MediaSessionId>,
    /// Indexes of the listed sessions that are new.
    pub added: Vec<usize>,
}

/// `known` must be oldest first: when an application has several sessions and one ends, the
/// older ones keep their id.
pub fn match_sessions(known: &[(MediaSessionId, &str)], listed: &[&str]) -> Matching {
    let mut taken = vec![false; listed.len()];
    let mut matching = Matching::default();
    for &(id, app) in known {
        let found = (0..listed.len()).find(|&i| !taken[i] && listed[i] == app);
        match found {
            Some(i) => {
                taken[i] = true;
                matching.kept.push((id, i));
            }
            None => matching.ended.push(id),
        }
    }
    matching.added = (0..listed.len()).filter(|&i| !taken[i]).collect();
    matching
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: MediaSessionId = MediaSessionId(0);
    const B: MediaSessionId = MediaSessionId(1);

    #[test]
    fn known_sessions_keep_their_id_when_another_one_comes_or_goes() {
        assert_eq!(
            match_sessions(&[(A, "spotify")], &["chrome", "spotify"]),
            Matching {
                kept: vec![(A, 1)],
                ended: vec![],
                added: vec![0],
            }
        );
        assert_eq!(
            match_sessions(&[(A, "spotify"), (B, "chrome")], &["spotify"]),
            Matching {
                kept: vec![(A, 0)],
                ended: vec![B],
                added: vec![],
            }
        );
    }

    #[test]
    fn sessions_of_one_application_are_paired_oldest_first() {
        assert_eq!(
            match_sessions(&[(A, "chrome"), (B, "chrome")], &["chrome"]),
            Matching {
                kept: vec![(A, 0)],
                ended: vec![B],
                added: vec![],
            }
        );
        assert_eq!(
            match_sessions(&[(A, "chrome")], &["chrome", "chrome"]),
            Matching {
                kept: vec![(A, 0)],
                ended: vec![],
                added: vec![1],
            }
        );
    }
}

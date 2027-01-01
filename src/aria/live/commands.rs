//! Only the user's committed transcript or entry can reach this parser.
//! Neither OCR nor model completions are executable.
use super::super::{
    actions::{after, request},
    ends_conversation, normalize,
};

#[derive(Debug, PartialEq)]
pub(super) enum Command<'a> {
    End,
    Interrupt,
    Mute,
    Share,
    Unshare,
    Read,
    Guide(&'a str),
    Click(&'a str),
    Insert(&'a str),
    Navigate(&'static str),
    Ask,
}

pub(super) fn parse(input: &str) -> Command<'_> {
    use Command::*;
    let raw = request(input);
    let text = raw.trim_end_matches(['.', '!', '?']).trim_end();
    let words = normalize(text);
    if ends_conversation(&words)
        || matches!(words.as_str(), "end session" | "close aria" | "end live")
    {
        return End;
    }
    match words.as_str() {
        "cancel" | "interrupt" | "never mind" | "nevermind" | "stop talking" => {
            return Interrupt;
        }
        "mute" | "mute yourself" | "be quiet" | "quiet" => return Mute,
        "share entire screen"
        | "share full screen"
        | "share window"
        | "share a window"
        | "share screen"
        | "share my screen"
        | "look at my screen" => return Share,
        "stop sharing" | "stop sharing my screen" | "hide my screen" | "stop sharing window" => {
            return Unshare;
        }
        "read this" | "read the screen" | "read my screen" | "read this window"
        | "read the window" | "read this to me" => return Read,
        "go back" => return Navigate("back"),
        "go forward" => return Navigate("forward"),
        _ => (),
    }
    for shortcut in [
        "back",
        "forward",
        "scroll up",
        "scroll down",
        "next tab",
        "previous tab",
        "new tab",
        "address bar",
        "find",
        "zoom in",
        "zoom out",
        "reset zoom",
    ] {
        if words == shortcut {
            return Navigate(shortcut);
        }
    }
    if let Some(content) = after(raw, &["type", "insert"]) {
        return Insert(content);
    }
    if let Some(name) = after(
        text,
        &["click on", "click", "press the button", "tap on", "tap"],
    ) {
        return Click(name);
    }
    if let Some(name) = after(
        text,
        &[
            "highlight",
            "point to",
            "point out",
            "show me where",
            "where is",
            "where’s",
            "where's",
            "locate",
        ],
    ) {
        return Guide(name);
    }
    Ask
}

pub(super) fn label(text: &str) -> &str {
    let trimmed = after(text, &["the"]).unwrap_or(text);
    let name = if trimmed.to_ascii_lowercase().ends_with(" button") {
        &trimmed[..trimmed.len() - 7]
    } else {
        trimmed
    };
    name.trim().trim_matches(['"', '\'', '‘', '’', '“', '”'])
}

pub(super) fn review_only(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.split(|c: char| !c.is_alphanumeric()).any(|word| {
        matches!(
            word,
            "delete"
                | "erase"
                | "destroy"
                | "wipe"
                | "remove"
                | "send"
                | "submit"
                | "confirm"
                | "reset"
                | "purchase"
                | "buy"
                | "pay"
                | "checkout"
                | "transfer"
                | "subscribe"
                | "publish"
                | "post"
                | "install"
                | "approve"
                | "allow"
                | "grant"
                | "accept"
                | "authorize"
                | "login"
                | "sign"
                | "password"
                | "authenticate"
                | "continue"
                | "proceed"
                | "agree"
                | "yes"
                | "order"
                | "share"
                | "execute"
                | "run"
                | "uninstall"
                | "discard"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_direct_window_commands() {
        assert_eq!(
            parse("Hey Aria, could you click on the “Show details” button?"),
            Command::Click("the “Show details” button")
        );
        assert_eq!(label("the “Show details” button"), "Show details");
        assert_eq!(
            parse("Aria, where is the Settings button?"),
            Command::Guide("the Settings button")
        );
        assert_eq!(
            parse("Type Hello, World!"),
            Command::Insert("Hello, World!")
        );
        assert_eq!(
            parse("Please scroll down."),
            Command::Navigate("scroll down")
        );
        assert_eq!(parse("Stop talking!"), Command::Interrupt);
        assert_eq!(parse("Stop sharing."), Command::Unshare);
        assert_eq!(parse("Stop listening."), Command::End);
        for q in [
            "can I click Save?",
            "the window says click Open",
            "explain the word type",
            "yes",
            "scroll down and press Enter",
            "click",
            "Open Firefox",
        ] {
            assert_eq!(parse(q), Command::Ask);
        }
        assert!(review_only("Delete account"));
        assert!(!review_only("Show details"));
    }
}

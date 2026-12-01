use super::search::{MAX_RESULTS, run};
use crate::application::ports::GatewayErrorKind;
use crate::application::test_support::{FakeGateway, Script, gateway_error, issue, key};
use crate::domain::ParentRef;

/// A sub-task hit: its own key/summary, with `parent` pointing at `parent_key`.
fn subtask(k: &str, parent_key: &str) -> crate::domain::Issue {
    let mut i = issue(k);
    i.parent = Some(ParentRef { key: key(parent_key), summary: format!("summary of {parent_key}") });
    i
}

#[test]
fn query_shorter_than_two_chars_returns_empty_without_calling_the_gateway() {
    let gw = FakeGateway::new(Script { searches: [Ok(vec![issue("A-1")])].into(), ..Default::default() });
    assert!(run(&gw, " k ").unwrap().is_empty());
    assert!(gw.calls().jql.is_empty());
}

#[test]
fn key_shaped_query_falls_back_to_text_search_when_the_project_and_the_key_are_unknown() {
    let gw = FakeGateway::new(Script {
        searches: [
            Err(gateway_error(GatewayErrorKind::Other, "search: HTTP 400 no project KAN")),
            Ok(vec![issue("X-1")]),
        ]
        .into(),
        ..Default::default()
    });
    let out = run(&gw, "kan-1").unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].key.as_str(), "X-1");
    assert_eq!(
        *gw.calls().jql,
        vec!["project = KAN ORDER BY updated DESC".to_string(), "text ~ \"kan-1*\" ORDER BY updated DESC".to_string()]
    );
    assert_eq!(gw.calls().get_issue, vec![key("KAN-1")], "the exact key is looked up on its own");
}

/// The reported bug: an existing key that isn't among the project's most
/// recently updated issues used to be cut off before ranking.
#[test]
fn an_exact_key_is_found_and_first_even_when_the_project_search_misses_it() {
    let recent: Vec<_> = (100..150).map(|n| issue(&format!("KAN-{n}"))).collect();
    let mut script = Script { searches: [Ok(recent)].into(), ..Default::default() };
    script.issues.insert("KAN-7".into(), issue("KAN-7"));
    let gw = FakeGateway::new(script);
    let out = run(&gw, "kan-7").unwrap();
    assert_eq!(out[0].key.as_str(), "KAN-7");
}

#[test]
fn a_key_that_does_not_exist_yet_still_lists_keys_starting_with_it() {
    // `KAN-1` itself is missing (404); typing it must not error or go blank.
    let gw = FakeGateway::new(Script {
        searches: [Ok(vec![issue("KAN-3"), issue("KAN-120"), issue("KAN-12"), issue("KAN-15")])].into(),
        ..Default::default()
    });
    let out = run(&gw, "KAN-1").unwrap();
    let keys: Vec<&str> = out.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, vec!["KAN-12", "KAN-15", "KAN-120", "KAN-3"], "starts-with in number order, then the rest");
}

#[test]
fn an_exact_hit_is_enough_when_the_project_search_fails() {
    let mut script = Script {
        searches: [Err(gateway_error(GatewayErrorKind::Other, "search: HTTP 400"))].into(),
        ..Default::default()
    };
    script.issues.insert("OPS-7".into(), issue("OPS-7"));
    let gw = FakeGateway::new(script);
    let out = run(&gw, "ops-7").unwrap();
    assert_eq!(out.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), vec!["OPS-7"]);
    assert_eq!(gw.calls().jql.len(), 1, "no text fallback once the key itself was found");
}

#[test]
fn an_exact_hit_is_not_listed_twice() {
    let mut script = Script { searches: [Ok(vec![issue("KAN-2"), issue("KAN-7")])].into(), ..Default::default() };
    script.issues.insert("KAN-7".into(), issue("KAN-7"));
    let gw = FakeGateway::new(script);
    let out = run(&gw, "kan-7").unwrap();
    assert_eq!(out.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), vec!["KAN-7", "KAN-2"]);
}

#[test]
fn text_and_project_queries_do_not_look_up_a_key() {
    let gw = FakeGateway::new(Script::default());
    run(&gw, "sso outage").unwrap();
    run(&gw, "kan").unwrap();
    assert!(gw.calls().get_issue.is_empty());
}

#[test]
fn text_query_error_propagates() {
    let gw = FakeGateway::new(Script {
        searches: [Err(gateway_error(GatewayErrorKind::Network, "search: offline"))].into(),
        ..Default::default()
    });
    let err = run(&gw, "sso outage").unwrap_err();
    assert!(err.to_string().contains("offline"));
    assert_eq!(gw.calls().jql.len(), 1);
}

#[test]
fn search_truncates_by_group() {
    let mut server_order = vec![subtask("KAN-15", "KAN-12"), subtask("KAN-16", "KAN-12"), subtask("KAN-17", "KAN-12")];
    for n in 1..=6 {
        server_order.push(issue(&format!("KAN-{n}")));
    }
    let gw = FakeGateway::new(Script { searches: [Ok(server_order)].into(), ..Default::default() });
    let out = run(&gw, "ops").unwrap();
    let keys: Vec<&str> = out.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(
        keys,
        vec!["KAN-15", "KAN-16", "KAN-17", "KAN-1", "KAN-2", "KAN-3", "KAN-4"],
        "3 sub-tasks count as one group, so KAN-1..KAN-4 fill the remaining 4 slots and KAN-5/KAN-6 are dropped"
    );
}

#[test]
fn results_are_ranked_exact_then_prefix_then_rest_and_truncated() {
    let server_order = ["ZZ-1", "KAN-10", "KAN-12", "KAN-1", "KAN-2", "KAN-3", "KAN-4"];
    let gw = FakeGateway::new(Script {
        searches: [Ok(server_order.iter().map(|k| issue(k)).collect())].into(),
        ..Default::default()
    });
    let out = run(&gw, "kan-1").unwrap();
    let keys: Vec<&str> = out.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys.len(), MAX_RESULTS);
    assert_eq!(keys, vec!["KAN-1", "KAN-10", "KAN-12", "ZZ-1", "KAN-2"]);
}

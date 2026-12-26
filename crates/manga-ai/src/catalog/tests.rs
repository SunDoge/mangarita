use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
};

#[test]
fn catalogue_urls_preserve_gateway_prefixes_and_match_the_selected_service() {
    for (protocol, base, expected) in [
        (
            Protocol::OpenAi,
            crate::DEEPSEEK_BASE_URL,
            "https://api.deepseek.com/models",
        ),
        (
            Protocol::OpenAi,
            OPENROUTER_BASE_URL,
            "https://openrouter.ai/api/v1/models",
        ),
        (
            Protocol::OpenAi,
            crate::OPENAI_BASE_URL,
            "https://api.openai.com/v1/models",
        ),
        (
            Protocol::Anthropic,
            crate::ANTHROPIC_BASE_URL,
            "https://api.anthropic.com/v1/models",
        ),
        (
            Protocol::OpenAi,
            "https://test.example/custom/v1/chat/completions/",
            "https://test.example/custom/v1/models",
        ),
        (
            Protocol::Anthropic,
            "https://test.example/claude/v1/messages",
            "https://test.example/claude/v1/models",
        ),
    ] {
        assert_eq!(
            protocol.models_url(base, "test").unwrap().as_str(),
            expected
        );
    }
    assert!(
        Protocol::OpenAi
            .models_url("https://test.example/v1/messages", "x")
            .is_err()
    );
    assert!(
        Protocol::Anthropic
            .models_url("https://test.example", "bad key")
            .is_err()
    );
}

fn mock(protocol: Protocol, replies: &[(&str, &str, &str)]) -> Result<Vec<ModelInfo>, Error> {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/provider/v1", socket.local_addr().unwrap());
    std::thread::scope(|scope| {
        let fetch = scope.spawn(|| protocol.list_models(&endpoint, "test-key"));
        for &(path, status, body) in replies {
            let (mut client, _) = socket.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = BufReader::new(&client).lines().map(Result::unwrap);
            assert_eq!(request.next().unwrap(), format!("GET {path} HTTP/1.1"));
            let headers = request
                .take_while(|line| !line.is_empty())
                .map(|line| line.to_ascii_lowercase())
                .collect::<Vec<_>>();
            let bearer = headers
                .iter()
                .any(|h| h == "authorization: bearer test-key");
            let api_key = headers.iter().any(|h| h == "x-api-key: test-key");
            let version = headers.iter().any(|h| h == "anthropic-version: 2023-06-01");
            assert_eq!(bearer, protocol == Protocol::OpenAi);
            assert_eq!(api_key, protocol == Protocol::Anthropic);
            assert_eq!(version, api_key);
            write!(client, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        drop(socket);
        fetch.join().unwrap()
    })
}

#[test]
fn chat_completions_catalog_deduplicates_ids_and_preserves_names_and_modalities() {
    let models = mock(
        Protocol::OpenAi,
        &[(
            "/provider/v1/models",
            "200 OK",
            r#"{"data":[
        {"id":"test/z","name":"Z","architecture":{"input_modalities":["text","image"]}},
        {"id":"deepseek-flash","display_name":"Flash"},{"id":"test/z"},{"id":" "},{}
    ]}"#,
        )],
    )
    .unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "deepseek-flash");
    assert_eq!(models[0].name, "Flash");
    assert_eq!(models[1].name, "Z");
    assert!(models[1].image_input);
}

#[test]
fn messages_catalog_honors_pagination_and_ignores_repeated_cursors() {
    let models = mock(
        Protocol::Anthropic,
        &[
            (
                "/provider/v1/models",
                "200 OK",
                r#"{"data":[{"id":"first"}],"has_more":true,"last_id":"first"}"#,
            ),
            (
                "/provider/v1/models?after_id=first",
                "200 OK",
                r#"{"data":[{"id":"second"}],"has_more":true,"last_id":"first"}"#,
            ),
        ],
    )
    .unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[1].id, "second");
}

#[test]
fn invalid_credentials_and_redirects_do_not_expose_error_bodies_or_follow_locations() {
    for status in ["401 Unauthorized", "307 Redirect\r\nLocation: /untrusted"] {
        let error = mock(
            Protocol::Anthropic,
            &[("/provider/v1/models", status, "test-key")],
        )
        .unwrap_err();
        assert!(matches!(
            error,
            Error::Response {
                status: 401 | 307,
                ..
            }
        ));
        assert!(!error.to_string().contains("test-key"));
    }
    assert!(matches!(
        mock(
            Protocol::OpenAi,
            &[("/provider/v1/models", "200 OK", r#"{"data":[]}"#)]
        ),
        Err(Error::EmptyCatalog)
    ));
}

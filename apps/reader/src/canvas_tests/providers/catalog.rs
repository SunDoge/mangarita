use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::mpsc,
};

fn lookup(ui: &mut TreeTester<Workspace>) -> (mpsc::Sender<()>, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/proxy/v1", listener.local_addr().unwrap());
    let (finish, done) = mpsc::channel();
    let (started, received) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        connection
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let request = BufReader::new(&connection)
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(request[0], "GET /proxy/v1/models HTTP/1.1");
        assert!(
            request
                .iter()
                .any(|line| line == "authorization: Bearer fixture-key")
        );
        assert!(request.iter().any(|line| line == "x-project: Test-Project"));
        started.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        let data = r#"{"data":[{"id":"a/beta"},{"id":"a/flash"}]}"#;
        write!(connection, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len()).unwrap();
    });
    add(ui, "OpenAI 兼容");
    replace(ui, "服务商名称", "Proxy");
    replace(ui, "API 地址", &base);
    replace(ui, "API 密钥", "fixture-key");
    click(ui, "添加请求头");
    replace(ui, "请求头名称 1", "X-Project");
    replace(ui, "请求头值 1", "Test-Project");
    assert_eq!(
        ui.view().providers.redact("echo Test-Project"),
        "echo [REDACTED]"
    );
    click(ui, "获取模型");
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(draft(ui).catalog.loading());
    assert!(!ui.view().is_busy());
    (finish, server)
}

#[test]
fn listing_models_keeps_the_form_live_and_preserves_the_entered_value() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    let (finish, server) = lookup(&mut ui);
    replace(&mut ui, "模型 ID", "handwritten");
    finish.send(()).unwrap();
    server.join().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while draft(&ui).catalog.loading() {
        assert!(Instant::now() < deadline);
        ui.source.update(|app| {
            app.poll();
        });
        ui.frame();
    }
    ui.advance(Duration::from_millis(180));
    assert_eq!(draft(&ui).model, "handwritten");
    assert_eq!(draft(&ui).catalog.models.len(), 2);
    click(&mut ui, "a/beta");
    assert_eq!(draft(&ui).model, "a/beta");
    replace(&mut ui, "模型 ID", "flash");
    ui.press_key("ArrowDown");
    ui.press_key("Enter");
    assert_eq!(draft(&ui).model, "a/flash");
    ui.click_button("添加");
    wait(&mut ui);
    let active = ui.view().providers.api().unwrap();
    assert_eq!(active.text_model, "a/flash");
    assert_eq!(active.key.as_str(), "fixture-key");
    assert_eq!(active.headers[0].value.as_str(), "Test-Project");
    let saved =
        settings::Providers::load(&ui.view().paths.as_ref().unwrap().credentials_file()).unwrap();
    assert_eq!(saved.active().unwrap().headers[0].name, "X-Project");
    assert_eq!(
        ui.view().providers.redact("echo Test-Project"),
        "echo [REDACTED]"
    );
    click_named(&mut ui, SemanticRole::Button, "编辑 Proxy");
    click(&mut ui, "删除请求头 1");
    click(&mut ui, "保存");
    wait(&mut ui);
    assert!(ui.view().providers.api().unwrap().headers.is_empty());
}

#[test]
fn changing_the_endpoint_invalidates_a_pending_catalogue_and_its_key() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    let (finish, server) = lookup(&mut ui);
    replace(&mut ui, "API 地址", "http://localhost:4321/v1");
    assert!(draft(&ui).key.is_empty());
    assert!(draft(&ui).headers.is_empty());
    assert!(!draft(&ui).catalog.loading());
    finish.send(()).unwrap();
    server.join().unwrap();
    ui.source.update(|app| {
        app.poll();
    });
    ui.frame();
    assert!(draft(&ui).catalog.models.is_empty());
    assert!(!draft(&ui).catalog.open);
    assert!(draft(&ui).catalog.error.is_none());
}

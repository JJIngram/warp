use std::path::Path;

use command::r#async::Command;
use command::Stdio;
use tempfile::TempDir;

use super::{
    detect_current_branch, detect_current_branch_display, extract_github_pull_request_url,
    github_web_url_from_remote, parse_git_blame_porcelain, parse_git_log_messages,
};

/// Helper: run a git command inside the given repo directory.
async fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .expect("failed to run git");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Creates a temp git repo with one commit and returns `(dir_handle, repo_path)`.
async fn init_repo() -> (TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let path = dir.path().to_path_buf();

    git(&path, &["init", "-b", "main"]).await;
    git(&path, &["config", "user.email", "test@test.com"]).await;
    git(&path, &["config", "user.name", "Test"]).await;
    git(&path, &["commit", "--allow-empty", "-m", "initial"]).await;

    (dir, path)
}

#[tokio::test]
async fn on_normal_branch_returns_branch_name() {
    let (_dir, repo) = init_repo().await;
    git(&repo, &["checkout", "-b", "feature-xyz"]).await;

    assert_eq!(detect_current_branch(&repo).await.unwrap(), "feature-xyz");
    assert_eq!(
        detect_current_branch_display(&repo).await.unwrap(),
        "feature-xyz"
    );
}

#[tokio::test]
async fn detached_head_raw_returns_head() {
    let (_dir, repo) = init_repo().await;
    git(&repo, &["checkout", "--detach", "HEAD"]).await;

    assert_eq!(detect_current_branch(&repo).await.unwrap(), "HEAD");
}

#[tokio::test]
async fn detached_head_display_returns_short_sha() {
    let (_dir, repo) = init_repo().await;
    let full_sha = git(&repo, &["rev-parse", "HEAD"]).await;
    git(&repo, &["checkout", "--detach", "HEAD"]).await;

    let result = detect_current_branch_display(&repo).await.unwrap();

    assert_ne!(
        result, "HEAD",
        "display variant should not return literal HEAD"
    );
    assert!(
        full_sha.starts_with(&result),
        "expected {full_sha} to start with {result}"
    );
}

#[tokio::test]
async fn detached_tag_display_returns_short_sha() {
    let (_dir, repo) = init_repo().await;
    git(&repo, &["tag", "v1.0"]).await;
    git(&repo, &["checkout", "v1.0"]).await;

    let full_sha = git(&repo, &["rev-parse", "HEAD"]).await;
    let result = detect_current_branch_display(&repo).await.unwrap();

    assert_ne!(result, "HEAD");
    assert!(
        full_sha.starts_with(&result),
        "expected {full_sha} to start with {result}"
    );
}

#[test]
fn parses_github_remote_urls() {
    assert_eq!(
        github_web_url_from_remote("git@github.com:owner/repo.git").as_deref(),
        Some("https://github.com/owner/repo")
    );
    assert_eq!(
        github_web_url_from_remote("ssh://git@github.com/owner/repo.git").as_deref(),
        Some("https://github.com/owner/repo")
    );
    assert_eq!(
        github_web_url_from_remote("https://github.com/owner/repo.git").as_deref(),
        Some("https://github.com/owner/repo")
    );
}

#[test]
fn extracts_pull_request_urls_from_commit_messages() {
    assert_eq!(
        extract_github_pull_request_url(
            "Add inline blame annotations (#123)",
            "https://github.com/owner/repo",
        )
        .as_deref(),
        Some("https://github.com/owner/repo/pull/123")
    );
    assert_eq!(
        extract_github_pull_request_url(
            "See https://github.com/owner/repo/pull/456",
            "https://github.com/owner/repo",
        )
        .as_deref(),
        Some("https://github.com/owner/repo/pull/456")
    );
}

#[test]
fn parses_porcelain_blame_lines() {
    let sha = "0123456789abcdef0123456789abcdef01234567";
    let output = format!(
        "{sha} 1 1 1\n\
         author Ada Lovelace\n\
         author-time 1700000000\n\
         summary Add inline blame annotations (#42)\n\
         filename src/main.rs\n\
         \tlet x = 1;\n"
    );
    let messages = parse_git_log_messages(&format!(
        "{sha}\x1fAdd inline blame annotations (#42)\n\nFull body\x1e"
    ));

    let blame =
        parse_git_blame_porcelain(&output, &messages, Some("https://github.com/owner/repo"));

    assert_eq!(blame.len(), 1);
    assert_eq!(blame[0].line_number, 1);
    assert_eq!(blame[0].author, "Ada Lovelace");
    assert_eq!(blame[0].summary, "Add inline blame annotations (#42)");
    assert_eq!(
        blame[0].full_message,
        "Add inline blame annotations (#42)\n\nFull body"
    );
    assert_eq!(
        blame[0].commit_url.as_deref(),
        Some("https://github.com/owner/repo/commit/0123456789abcdef0123456789abcdef01234567")
    );
    assert_eq!(
        blame[0].pull_request_url.as_deref(),
        Some("https://github.com/owner/repo/pull/42")
    );
}

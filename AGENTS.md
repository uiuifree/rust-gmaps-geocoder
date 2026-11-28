# AGENTS.md

AIエージェント・コントリビューター向けの開発ガイド。

## プロジェクト概要

Google Maps Platform の Geocoding API（住所→座標・座標→住所・Place ID→住所）だけを扱う非同期クライアント。
従来のエンドポイント（API キーのみ）に加え、`v4` モジュールで Geocoding API v4 の正式版のメソッドすべて
（住所・座標・Place ID・行き先。API キーか OAuth のトークン）を扱う。crate 名は 0.3 から `gmaps-geocoder`（0.2 までは `uiuifree-gmaps-geocoder`）。ほかの Maps API（Places / Routes / Static Maps 等）は入れない。

- 依存は `reqwest`（rustls）/ `serde` / `serde_json` / `thiserror` に留める
- 公開 API は `GeocodingClient` + `GeocodeRequest`（ビルダ）+ 結果型（`GeocodeResult` ほか）に集約する。
  v4 は `v4` モジュールに閉じる（`v4::Client` / `v4::Auth` / リクエスト4種 / 結果型）。
  v4 に正式版のメソッドが増えたら足す（v4beta / v4alpha の項目は入れない）
- **トークンの取得・更新をクレートに入れない**（v4）。呼び出し側が認証ライブラリ
  （google-cloud-auth など）で作ったヘッダーを `Auth::Headers` で渡す。依存に認証ライブラリを足さない
- `status` が `OK` / `ZERO_RESULTS` 以外は `Error` にする（成功扱いにしない）
- **再試行・バックオフ・キャッシュをクレートに入れない**（呼び出し側の領分。
  クレートは `is_retryable()` で分類だけ返す）。`reqwest` 既定のプロトコル NACK 再試行は
  通信の裏方なので残している（止めるなら利用者が `reqwest::retry::never()` で組んだ
  クライアントを `with_http_client` に渡す）
- API キーはログ・`Debug`・エラー文面に出さない（`[REDACTED]`・URL から `key=` を除去）。
  v4 はキーもトークンもヘッダーで送り、URL に載せない
- 未知の `status` / `location_type` は `Other(String)` で受ける（前方互換）
- 既定のテストはネットワーク不要（`wiremock` のモックサーバー + JSON のパース）。
  実 API を叩くのは `examples/` と `tests/live.rs`・`tests/live_v4.rs`（`#[ignore]` 付き）だけで、CI では走らせない

## コマンド

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
GOOGLE_MAPS_API_KEY=... cargo run --example geocode   # 実 API の確認
GOOGLE_MAPS_API_KEY=... cargo test --test live -- --ignored --nocapture   # 実 API のライブテスト（課金あり）
# v4 の実 API の確認（課金あり）。値は .env（git の管理外）に置く: GMAPS_TEST_SERVICE_ACCOUNT=<なりすますサービスアカウント>
set -a; . ./.env; set +a
export GOOGLE_OAUTH_ACCESS_TOKEN="$(gcloud auth print-access-token --impersonate-service-account="$GMAPS_TEST_SERVICE_ACCOUNT")"
cargo run --example geocode_v4
cargo test --test live_v4 -- --ignored --nocapture   # v4 のライブテスト（課金あり）
```

## 構成

- `src/lib.rs` — crate ドキュメント・再エクスポート
- `src/client.rs` — `GeocodingClient`（HTTP）と `GeocodeRequest`（ビルダ。`japan()` = 日本向け既定）
- `src/types.rs` — `GeocodeStatus` / `LocationType`（`precision_rank` / `is_street_level`）/ `Component`
- `src/model.rs` — レスポンスの型・住所要素ヘルパー・`most_precise`
- `src/error.rs` — `Error`（`is_retryable`。v4 の失敗は `Rpc` / `BuildRequest`）
- `src/v4/mod.rs` — Geocoding API v4 のクライアント（`Client` / `Auth`・4メソッド・クエリと本文の組み立て）
- `src/v4/request.rs` — v4 のリクエスト（`AddressRequest` / `LocationRequest` / `PlaceRequest` / `DestinationsRequest`）
- `src/v4/model.rs` — v4 のレスポンスの型と列挙（未知の値は `Other`）
- `tests/http.rs` — モックサーバーでの結合テスト
- `tests/http_v4.rs` — v4 のモックサーバーでの結合テスト（パスのエンコード・認証ヘッダー・エラーの分類）
- `tests/live.rs` — 実 API に対するライブテスト（全て `#[ignore]`。`--ignored` を付けたときだけ走る）
- `tests/live_v4.rs` — v4 の実 API に対するライブテスト（同上。OAuth のトークンで動く。未対応の項目の検出を含む）
- `examples/geocode.rs` — 実 API の動作確認
- `examples/geocode_v4.rs` — v4 の実 API の動作確認（OAuth のトークン）
- `README.md`（英語・正）/ `README.ja.md`（日本語）/ `llms.txt`（AI 向け要約）

## ドキュメントの言語

- **rustdoc（`///` と `//!`）と `examples/` の出力は英語**。docs.rs は英語圏の検索・AI が読む面なので、
  公開 API の説明はここに英語で書く
- **実装コメント（`//`）とテスト名は日本語のまま**。公開されないので、書きやすさを優先する
- README は英語が正（`README.md`）で、日本語版（`README.ja.md`）は同じ構成を保つ。
  **どちらか片方だけ直さない**

## 変更時の注意

- Google の規約（結果のキャッシュは30日まで・Google 地図との併用・帰属表示）はクレートで強制できない。README の注意書きを消さない
- 公開 API を足す・変えるときは rustdoc（`# Errors` / 例つき）・両方の README・`llms.txt`・`CHANGELOG.md` を揃える
- crates.io のメタデータ（`description` / `keywords` / `categories`）は検索の入口。名前を変えたら合わせて見直す

# gmaps-geocoder

[![crates.io](https://img.shields.io/crates/v/gmaps-geocoder.svg)](https://crates.io/crates/gmaps-geocoder)
[![docs.rs](https://img.shields.io/docsrs/gmaps-geocoder)](https://docs.rs/gmaps-geocoder)
[![CI](https://github.com/uiuifree/rust-gmaps-geocoder/actions/workflows/ci.yml/badge.svg)](https://github.com/uiuifree/rust-gmaps-geocoder/actions/workflows/ci.yml)
[![MSRV 1.88](https://img.shields.io/badge/MSRV-1.88-blue.svg)](https://blog.rust-lang.org/)
[![license: MIT](https://img.shields.io/crates/l/gmaps-geocoder.svg)](LICENSE)

**Google Maps Geocoding API の非同期 Rust クライアント。** 住所から緯度経度（forward）、
座標から住所（reverse）、Place ID から両方を引く。結果は型付き、失敗は呼び出し側が判断できる形で
返り、API キーはログに出ない。[`v4`](#geocoding-api-v4api-キーなし) モジュールは Geocoding API v4 を呼ぶ。
v4 は OAuth のトークンも受け付けるので、チームでキーを共有せず、各自の Google ログインで引ける。

> 0.1〜0.2 は `uiuifree-gmaps-geocoder` という名前で公開していた。0.3 から crate 名は
> `gmaps-geocoder`。依存の名前と `use uiuifree_gmaps_geocoder` を `use gmaps_geocoder` に直す。

[English README](README.md) · [APIドキュメント](https://docs.rs/gmaps-geocoder) · [llms.txt](llms.txt) · [変更履歴](CHANGELOG.md)

**Geocoding だけ**を扱う。従来の `/maps/api/geocode/json` と、Geocoding API v4 の正式版のメソッドすべて（`/v4/geocode/address`・`/location`・`/places`・`/destinations`）に絞っており、
Places / Routes / Static Maps・地図描画は入れない（Google Maps Platform 全体を使いたいなら
別のクレートのほうが合う）。

## 目次

- [このクレートの中身](#このクレートの中身)
- [インストール](#インストール)
- [使い方](#使い方)
- [レシピ集](#レシピ集)
- [Geocoding API v4（API キーなし）](#geocoding-api-v4api-キーなし)
- [API 早見表](#api-早見表)
- [挙動: ステータスとエラー](#挙動-ステータスとエラー)
- [Google の規約（呼び出し側の責務）](#google-の規約呼び出し側の責務)
- [未対応（意図的な割り切り）](#未対応意図的な割り切り)
- [使わないほうがいい場合](#使わないほうがいい場合)
- [よくある質問](#よくある質問)
- [開発](#開発)

## このクレートの中身

**Geocoding API（従来と v4）の機能は網羅し、それ以外は持たない。**

- **3つの引き方** — 住所→座標（forward）／座標→住所（reverse）／Place ID→住所・座標
- **全リクエストパラメータ** — `language` / `region` / `bounds`（範囲バイアス）/
  `components`（絞り込み）/ `result_type`・`location_type`（reverse フィルタ）/
  `extra_computations=ADDRESS_DESCRIPTORS`（ベータ）
- **全レスポンス項目** — 座標・精度・viewport/bounds・`address_components`・`types`・
  `place_id`・`plus_code`（結果／トップレベル両方）・`postcode_localities`・`partial_match`・
  `address_descriptor`
- **文字列でなく型** — `GeocodeStatus` / `LocationType` は enum。未知の値は `Other(String)` に
  落ちるので、Google 側に新しい値が増えてもパースは壊れない
- **住所要素ヘルパー** — `postal_code()` / `prefecture()` / `locality()` / `country()` /
  `component("route")`、加えて一番正確な1件を選ぶ `most_precise(&results)`
- **失敗を判断できる形で返す** — 再試行の方針を持たず、`Error::is_retryable()` が
  「待って投げ直す価値があるか」を答える。バックオフとキューイングは呼び出し側の領分
- **API キーがログに出ない** — エラーからは URL ごと除去され、`Debug` は `[REDACTED]` 表示
- **依存が薄い** — `reqwest`(rustls) / `serde`・`serde_json` / `thiserror`。
  OpenSSL も重量級フレームワークも要らない
- **結果を保存できる** — 全モデル（v4 も）が `Serialize` + `Deserialize`。取得結果をそのまま保存・再送できる
- **日本の住所に強い** — `GeocodeRequest::japan(address)` 一発で
  `language=ja` / `region=jp` / `components=country:JP`

## インストール

```sh
cargo add gmaps-geocoder tokio --features tokio/macros,tokio/rt-multi-thread
```

`Cargo.toml` に直接書く場合:

```toml
[dependencies]
gmaps-geocoder = "0.3"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

**Geocoding API を有効にした** Google Maps Platform の API キーが要る
（[取得手順](https://developers.google.com/maps/documentation/geocoding/get-api-key)）。
[v4](#geocoding-api-v4api-キーなし) なら API キーの代わりに OAuth のトークンでもよい。
リクエストは Google の従量課金対象。

## 使い方

```rust
use gmaps_geocoder::GeocodingClient;

#[tokio::main]
async fn main() -> Result<(), gmaps_geocoder::Error> {
    let client = GeocodingClient::new(std::env::var("GOOGLE_MAPS_API_KEY").unwrap());

    // 住所 → 座標
    for r in client.geocode("東京都渋谷区道玄坂1-1-1").await? {
        let loc = r.location();
        println!(
            "{} => {}, {} [{}] 〒{:?} / {:?}",
            r.formatted_address,
            loc.lat,
            loc.lng,
            r.geometry.location_type, // ROOFTOP / RANGE_INTERPOLATED / ...
            r.postal_code(),
            r.prefecture(),
        );
    }

    // 座標 → 住所
    for r in client.reverse_geocode(35.6580, 139.6994).await? {
        println!("{}", r.formatted_address);
    }
    Ok(())
}
```

`geocode` は Google の関連度順に並んだ `Vec<GeocodeResult>` を返す。
**該当なしはエラーにしない**（`ZERO_RESULTS` は空の `Vec`）。

## レシピ集

### 3つの引き方

```rust
client.geocode("東京都渋谷区道玄坂1-1-1").await?;               // 住所 → 座標
client.reverse_geocode(35.6580, 139.6994).await?;               // 座標 → 住所
client.geocode_place_id("ChIJN1t_tDeuEmsRUsoyG83frY4").await?;  // Place ID → 住所
```

### 一番正確な1件を選ぶ

```rust
use gmaps_geocoder::most_precise;

// ROOFTOP > RANGE_INTERPOLATED > GEOMETRIC_CENTER > APPROXIMATE の順で最良を1件
//（同順位なら Google の並び順どおり先頭が勝つ）
let best = most_precise(&results);

// 番地レベルまで特定できたか。市区町村や郵便番号の中心止まりなら false
let street_level = results.iter().any(|r| r.geometry.location_type.is_street_level());
```

### 日本の住所

```rust
use gmaps_geocoder::GeocodeRequest;

// language=ja + region=jp + components=country:JP をまとめて適用
let results = client.send(GeocodeRequest::japan("東京都渋谷区渋谷2-24-12")).await?;
let r = &results[0];
(r.prefecture(), r.locality(), r.postal_code()); // ("東京都", "渋谷区", "150-0002")
```

### 全パラメータ

```rust
use gmaps_geocoder::{Bounds, Component, GeocodeRequest, GeocodingClient, LatLng, LocationType};

let client = GeocodingClient::new("YOUR_API_KEY");

// forward: 言語・地域バイアス・範囲バイアス・コンポーネント絞り込み
let req = GeocodeRequest::address("道玄坂")
    .language("ja")
    .region("jp")
    .bounds(Bounds {
        southwest: LatLng { lat: 35.5, lng: 139.5 },
        northeast: LatLng { lat: 35.8, lng: 139.9 },
    })
    .component(Component::Country("JP")); // 複数呼ぶと AND
let results = client.send(req).await?;

// reverse: 結果種別・精度で絞る
let req = GeocodeRequest::reverse(35.658, 139.6994)
    .result_type("street_address")
    .location_type(LocationType::Rooftop);
let results = client.send(req).await?;

// トップレベルの plus_code など、レスポンス全体が要るとき
let resp = client.send_response(GeocodeRequest::reverse(35.658, 139.6994)).await?;
println!("{:?}", resp.plus_code);
```

### 再試行は呼び出し側で書く

このクレートは投げ直しをしない。分類は `Error::is_retryable()` が引き受けるので、
自前のループは短く済む:

```rust
use std::time::Duration;

let mut delay = Duration::from_millis(500);
let results = loop {
    match client.geocode(address).await {
        Ok(results) => break results,
        Err(e) if e.is_retryable() && delay < Duration::from_secs(8) => {
            tokio::time::sleep(delay).await;
            delay *= 2;
        }
        Err(e) => return Err(e),
    }
};
```

クレート側に入れないのは意図的で、1リクエストにいくら使えるか・ジッターが要るか・
失敗をキューに戻すべきかを知っているのは呼び出し側だけだからです。

### HTTP クライアントを差し替える

```rust
// 既定は全体タイムアウト10秒。プロキシ・タイムアウト・接続プールを変えたいときはこちら
let http = reqwest::Client::builder()
    .timeout(std::time::Duration::from_secs(30))
    .build()?;
let client = GeocodingClient::with_http_client("YOUR_API_KEY", http);
```

### エラーを扱う

```rust
use gmaps_geocoder::{Error, GeocodeStatus};

match client.geocode(address).await {
    Ok(results) if results.is_empty() => { /* ZERO_RESULTS: 該当なし。エラーではない */ }
    Ok(results) => { /* 結果を使う */ }
    Err(Error::Api { status: GeocodeStatus::RequestDenied, message }) => {
        // キー不正・API 未有効化・課金停止。再試行しても直らないので設定を直す
        eprintln!("denied: {message:?}");
    }
    Err(e) if e.is_retryable() => { /* 一時的な失敗。自分の都合で待って投げ直す */ }
    Err(e) => return Err(e),
}
```

## Geocoding API v4（API キーなし）

従来のエンドポイントは API キーしか受け付けない。Geocoding API v4 は **OAuth 2.0 の
アクセストークン**も受け付けるので、キーを誰とも共有しなくてよい。各自が自分の Google アカウントで
ログインしてサービスアカウントになりすます。Cloud Run では実行環境のサービスアカウントを使い、
CI（GitHub Actions など）では Workload Identity 連携を設定する。
`gmaps_geocoder::v4` は **v4 の正式版のメソッドすべて**を扱う:

| 引き方 | メソッド | リクエストの作り方 |
| --- | --- | --- |
| 住所 → 座標 | `geocode_address` | `AddressRequest::new / japan / postal` + `.language_code / .region_code / .location_bias` |
| 座標 → 住所 | `geocode_location` | `LocationRequest::new(lat, lng)` + `.language_code / .region_code / .result_type / .granularity` |
| Place ID → 住所・座標 | `geocode_place` | `PlaceRequest::new(place_id)` + `.language_code / .region_code` |
| 行き先: 入口・到着地点（乗り降り・駐車）・目印 | `search_destinations` | `DestinationsRequest::place / address / postal / location` + `.travel_mode / .place_filter / .field_mask` |

`search_destinations` はいつもフィールドの指定（field mask）を送る（指定しなければ `*`）。
このメソッドは既定で返す項目が無く、指定の無いリクエストはエラーになるため。

**トークンの取得はクレートの外。** 認証ライブラリが作るヘッダーをそのまま渡す。たとえば
[`google-cloud-auth`](https://crates.io/crates/google-cloud-auth) の `Credentials::headers` は
`authorization`（請求先のプロジェクトを指定していれば `x-goog-user-project` も）を含む。
ヘッダーは問い合わせのたびに取り直す（トークンのキャッシュと更新は認証ライブラリが受け持つ）。
下の例は `google-cloud-auth` と `http` を使う（どちらも依存に足す）。`google-cloud-auth` は Rust 1.91 以上が要る（このクレート自体は 1.88 以上）:

```rust
// Result<_, Box<dyn std::error::Error>> を返す async fn の中で
use google_cloud_auth::credentials::{impersonated, Builder, CacheableResource};
use gmaps_geocoder::v4::{most_precise, AddressRequest, Auth, Client};

// 自分のログイン（gcloud auth application-default login）で、サービスアカウントになりすます
let me = Builder::default().build()?;
let credentials = impersonated::Builder::from_source_credentials(me)
    .with_target_principal("geocoder@your-project.iam.gserviceaccount.com")
    .build()?;

let headers = match credentials.headers(http::Extensions::new()).await? {
    CacheableResource::New { data, .. } => data,
    CacheableResource::NotModified => return Err("認証ライブラリがヘッダーを返さなかった".into()),
};
let results = Client::new()
    .geocode_address(&Auth::Headers(headers), &AddressRequest::japan("東京都渋谷区渋谷2-24-12"))
    .await?;
if let Some(best) = most_precise(&results) {
    // 35.6579, 139.7040 ROOFTOP
    println!("{}, {} {}", best.location.latitude, best.location.longitude, best.granularity);
}
```

API キーでも使える: `Auth::ApiKey(key)` はキーを `X-Goog-Api-Key` ヘッダーで送り、URL には載せない。
`v4::Client::new()` はリダイレクトに従わないので、キーがほかのホストへ送られることはない。
`with_http_client` で自前のクライアントを渡すときも `.redirect(reqwest::redirect::Policy::none())` で組む。

Google Cloud 側の準備:

- `geocoding-backend.googleapis.com`（v4 を含む Geocoding API）を有効にする。なりすますなら
  `iamcredentials.googleapis.com` も
- **鍵を作らない**サービスアカウントを作り、そのプロジェクトの
  `roles/serviceusage.serviceUsageConsumer` だけを付ける。料金はそのプロジェクトにつく
- 使う人（またはグループ）に、**サービスアカウントそのもの**への
  `roles/iam.serviceAccountTokenCreator` を付ける（プロジェクトには付けない）

従来のモジュールとの違い:

| | 従来（`GeocodingClient`） | v4（`v4::Client`） |
| --- | --- | --- |
| 認証 | API キー | API キーか OAuth のトークン（`Auth`） |
| 引き方 | 住所→座標・座標→住所・Place ID | 住所→座標・座標→住所・Place ID・行き先 |
| 座標 | `location().lat` / `.lng` | `location.latitude` / `.longitude` |
| 精度 | `LocationType` | `Granularity`（`ROOFTOP`・`RANGE_INTERPOLATED`・`GEOMETRIC_CENTER`・`APPROXIMATE`、未知の値は `Other`） |
| `partial_match` | あり | 返らない。結果の住所要素と入力を自分で突き合わせる |
| 該当なし | `Ok(vec![])` | 住所・行き先: `Ok(vec![])`、座標: 空の `results`、Place ID: Google の `Err(Error::Rpc)` |
| 失敗 | `status` 付きの `Error::Api` | HTTP ステータスと `google.rpc.Status` 付きの `Error::Rpc` |

## API 早見表

| 項目 | 役割 |
| --- | --- |
| `GeocodingClient::new(key)` | 全体タイムアウト10秒のクライアント |
| `::with_http_client(key, reqwest::Client)` | `reqwest::Client` を自前で用意する |
| `.with_base_url(url)` | 接続先を差し替える（テスト・プロキシ） |
| `.geocode(address)` | 住所 → 座標 → `Result<Vec<GeocodeResult>, Error>` |
| `.reverse_geocode(lat, lng)` | 座標 → 住所 → `Result<Vec<GeocodeResult>, Error>` |
| `.geocode_place_id(place_id)` | Place ID → 住所 → `Result<Vec<GeocodeResult>, Error>` |
| `.send(GeocodeRequest)` | オプション付きリクエストを送る |
| `.send_response(GeocodeRequest)` | 同上。レスポンス全体（`GeocodeResponse`）を返す |
| `GeocodeRequest::address / japan / reverse / place_id` | リクエストの作り方4種 |
| `.language / .region / .bounds / .component / .result_type / .location_type / .address_descriptors` | オプション |
| `GeocodeResult::location()` | 結果の `LatLng` |
| `.postal_code() / .prefecture() / .locality() / .country() / .component(type)` | 住所要素ヘルパー |
| `LocationType::precision_rank() / .is_street_level()` | 精度の比較・判定 |
| `most_precise(&results)` | 一番正確な1件 |
| `Error::is_retryable()` | 待って投げ直す価値があるか |
| `v4::Client::new()` / `::with_http_client(reqwest::Client)` / `.with_base_url(url)` | v4 のクライアント（既定は全体タイムアウト10秒） |
| `v4::Client::geocode_address(&Auth, &AddressRequest)` | v4 の住所 → 座標 → `Result<Vec<v4::GeocodeResult>, Error>` |
| `v4::Client::geocode_location(&Auth, &LocationRequest)` | v4 の座標 → 住所 → `Result<v4::GeocodeLocationResponse, Error>`（結果と Plus Code） |
| `v4::Client::geocode_place(&Auth, &PlaceRequest)` | v4 の Place ID → `Result<v4::GeocodeResult, Error>` |
| `v4::Client::search_destinations(&Auth, &DestinationsRequest)` | v4 の行き先 → `Result<Vec<v4::Destination>, Error>` |
| `v4::Auth::Headers(HeaderMap)` / `v4::Auth::ApiKey(key)` | 認証ライブラリが作ったヘッダーか、API キー |
| `v4::AddressRequest::new / japan / postal` + `.language_code / .region_code / .location_bias` | v4 の住所のリクエスト（`japan` = `languageCode=ja`・`regionCode=jp`、`postal` は `v4::PostalAddress` を渡す） |
| `v4::GeocodeResult::component(type)` / `v4::PlaceView::component(type)` / `v4::most_precise(&results)` | 種類を指定した住所要素 / 一番正確な1件 |

## 挙動: ステータスとエラー

| Google の `status` / 通信 | このクレートの扱い |
| --- | --- |
| `OK` | `Ok(results)` |
| `ZERO_RESULTS` | `Ok(vec![])` — 該当なしはエラーにしない |
| `OVER_QUERY_LIMIT`・`UNKNOWN_ERROR` | `Err(Error::Api)`・`is_retryable() == true` |
| HTTP 429・5xx・タイムアウト・接続失敗 | `Err(Error::Http)`・`is_retryable() == true` |
| `REQUEST_DENIED`・`INVALID_REQUEST`・`OVER_DAILY_LIMIT` | `Err(Error::Api)`・`is_retryable() == false`（投げ直しても直らない） |
| v4: HTTP 429・500・502・503・504 | `Err(Error::Rpc)`・`is_retryable() == true` |
| v4: そのほかの HTTP エラー（401 トークン切れ・403 API 未有効化や権限なし・400・リダイレクトなど） | `Err(Error::Rpc)`・`is_retryable() == false` |
| v4: リクエストを組み立てられない（空の住所・郵便の形式の住所・Place ID・フィールドの指定、有限でない座標、座標以外の行き先の検索への `place_filter`、接続先 URL、API キーの形） | `Err(Error::BuildRequest)`・`is_retryable() == false`（何も送っていない） |

- **再試行の方針を持たない。** 勝手な投げ直し・キューイング・キャッシュはせず、失敗は
  1回目でそのまま返る（クレートの下の `reqwest` は、サーバが処理前にプロトコル層で
  拒否したリクエストだけ投げ直す。方針ではなく通信の裏方で、サーバが処理したものが
  二度送られることはない。これも止めるなら `reqwest::retry::never()` で組んだクライアントを
  `with_http_client` に渡す）
- `Error::is_retryable()` は、既にある再試行層に繋ぐための分類。API のステータスと通信の失敗を
  まとめて判定するので、`reqwest` の内部を呼び出し側で場合分けしなくてよい
- **API キーはエラーに出ない。** `Error` は `reqwest::Error` から URL（`key=` を含む）を
  除去して保持し、`GeocodingClient` の `Debug` は `api_key: "[REDACTED]"` と表示する。
  エラーはそのままログに流してよい。v4 ではキーもトークンもヘッダーで送り URL に載せず、
  `Auth` の `Debug` も `[REDACTED]` と表示する

## Google の規約（呼び出し側の責務）

ライブラリでは強制できないので、利用者が守る必要がある。

- ジオコーディング結果のキャッシュは**最大30日**まで。`place_id` は保存してよい。
  このクレートが一切キャッシュを持たないのはこのため
- 結果の表示には原則として Google 地図の併用と帰属表示が要る
- 判断は[最新の規約](https://cloud.google.com/maps-platform/terms)で確認すること
  （ここの要約は法的助言ではない）

## 未対応（意図的な割り切り）

- 再試行・バックオフ・`Retry-After` ヘッダの解釈（分類は `Error::is_retryable()` が担い、
  待つかどうかは呼び出し側が決める）
- `extra_computations=BUILDING_AND_ENTRANCES`（建物外形・入口のベータ）
- キャッシュ・リクエストの重複排除（同一住所の再問い合わせ抑制・課金管理は呼び出し側の責務）
- Geocoding 以外の Google Maps Platform API（Places / Routes / Time Zone / Elevation …）

## 使わないほうがいい場合

- **オフラインで動かしたい** — 内蔵データ型のクレートを使う（日本なら郵便番号→町名は
  `jp-address-search`、座標→町名は `japan-reverse-geocoder`）
- **Geocoding 以外の Google Maps Platform も使う** — `google_maps` のような
  プラットフォーム全体をカバーするクレートのほうが合う
- **プロバイダ非依存にしたい**（Nominatim / OpenCage など）— このクレートは Google の
  レスポンス形状を直接扱う設計
- **座標を無期限に保存したい** — Google の規約が許していない

## よくある質問

### 住所から緯度経度を取るには？

`GeocodingClient::new(api_key).geocode("<住所>").await?` が `Vec<GeocodeResult>` を返す。
`result.location()` で `LatLng { lat, lng }`。[使い方](#使い方)を参照。

### 座標から住所（逆ジオコーディング）は？

`client.reverse_geocode(lat, lng).await?` の `formatted_address` を読む。
`.result_type("locality")` や `.location_type(LocationType::Rooftop)` で絞り込める。

### 存在しない住所を渡したら？

`Ok(vec![])` が返る（Google の `ZERO_RESULTS`）。`Err` になるのは本当の失敗だけ。

### `OVER_QUERY_LIMIT`（レート上限）は再試行される？

されない（1回の呼び出しは1リクエスト）。代わりに分類だけ返す。`Error::is_retryable()` は
`OVER_QUERY_LIMIT`・`UNKNOWN_ERROR`・HTTP 429・5xx・タイムアウト・接続失敗で `true`、
キー不正・不正リクエスト・日次枠切れで `false`。ループの書き方は
[再試行は呼び出し側で書く](#再試行は呼び出し側で書く)。

### API キーなしで使える？

使える。[`v4`](#geocoding-api-v4api-キーなし) モジュールに OAuth のトークン（`Auth::Headers`）を渡す。
たとえば自分の Google ログインでサービスアカウントになりすましたトークン。
従来のエンドポイントは API キーしか受け付けない。

### ログから API キーが漏れない？

漏れない。エラーは URL（`key=` が乗る場所）を持たず、クライアントの `Debug` は
`[REDACTED]` を表示する。キーの取得元は呼び出し側が決める（`String` を渡すだけ）。

### 結果が十分な精度か判断するには？

`result.geometry.location_type` を見る。`is_street_level()` は `ROOFTOP` /
`RANGE_INTERPOLATED` で true、市区町村や郵便番号の中心では false。
複数結果から最良を選ぶなら `most_precise(&results)`。

### キャッシュはある？

無い。意図的に持っていない（キャッシュ・重複排除・課金管理は呼び出し側の責務。
そもそも Google の規約でも30日までしか持てない）。

### 必要な非同期ランタイムは？

Tokio。`reqwest` が要求する。クレート自体は `tokio` に直接依存していない。

### 対応する Rust の下限バージョンは？

1.88。`rust-version` で宣言し、CI で検査している。

### Google を叩かずにテストするには？

モックサーバーに向ける: `GeocodingClient::new(key).with_base_url(mock.uri())`
（v4 は `v4::Client::new().with_base_url(mock.uri())`。API の根元を渡し、メソッドのパスは後ろに足される）。
このクレート自身の `tests/http.rs` と `tests/http_v4.rs` がまさにその方式（wiremock・ネットワーク不要）。

## 開発

```sh
cargo test                                     # 単体＋HTTP結合テスト。ネットワーク不要
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
GOOGLE_MAPS_API_KEY=xxxx cargo run --example geocode -- "東京都渋谷区道玄坂1-1-1"
```

テストはパース・ステータス解釈・住所要素ヘルパー・クエリ組み立て・`Serialize` 往復に加え、
wiremock による HTTP 結合テストで実挙動（1回の呼び出しが本当に1リクエストか・エラーの分類・
クエリエンコードの Google 互換性・キー非漏洩）を検証する。

### ライブテスト（実 API）

`tests/live.rs` は実際の Google API を叩く。全て `#[ignore]` なので `cargo test` でも CI でも
走らない。実サービスに対して確かめたいときだけ明示的に実行する（1回でおよそ十数リクエストの課金）:

```sh
GOOGLE_MAPS_API_KEY=xxxx cargo test --test live -- --ignored --nocapture
```

モックでは絶対に落ちないところを見ている: 組み立てたクエリを Google が受け付けるか、
`japan()` で本当に日本語の住所要素が返るか、Place ID で引き直すと同じ場所に戻るか、
本物の `REQUEST_DENIED` でもキーがエラーに出ないか、そして**レスポンスに未対応の項目が
増えていないか**。

### 実 API での確認

確認に使う値は、リポジトリ直下の `.env`（git の管理外）に置く:

```sh
# v4: 自分の Google ログインでなりすますサービスアカウント（料金はそのプロジェクトにつく）
GMAPS_TEST_SERVICE_ACCOUNT=geocoder@your-project.iam.gserviceaccount.com
# 従来のエンドポイント: API キー
GOOGLE_MAPS_API_KEY=xxxx
```

読み込んでから、自分のログインで取ったトークンで v4 を1件呼ぶ:

```sh
set -a; . ./.env; set +a
GOOGLE_OAUTH_ACCESS_TOKEN="$(gcloud auth print-access-token --impersonate-service-account="$GMAPS_TEST_SERVICE_ACCOUNT")" \
  cargo run --example geocode_v4 -- "東京都渋谷区渋谷2-24-12"
```

自分のアカウントに、そのサービスアカウントへの `roles/iam.serviceAccountTokenCreator` が要る
（ほかの準備は [Geocoding API v4](#geocoding-api-v4api-キーなし) を見る）。

v4 のライブテスト（`tests/live_v4.rs`。`tests/live.rs` と同じく `#[ignore]`）も同じトークンで動き、
モックでは確かめられないところを見る: リクエストを Google が受け付けるか、無効なトークンが
エラーに出ないか、実際のレスポンスが `Serialize` で往復できるか、未対応の項目が増えていないか:

```sh
GOOGLE_OAUTH_ACCESS_TOKEN="$(gcloud auth print-access-token --impersonate-service-account="$GMAPS_TEST_SERVICE_ACCOUNT")" \
  cargo test --test live_v4 -- --ignored --nocapture
```

コントリビューターと AI エージェント向けの手引きは [AGENTS.md](AGENTS.md)、
機械可読の要約は [llms.txt](llms.txt) にある。

## ライセンス

MIT（[LICENSE](LICENSE)）。

このプロジェクトは Google と提携も後援もされていない。"Google Maps" は Google LLC の商標。

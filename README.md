# tsclientlib, maintained fork

[English](#english) | [Italiano](#italiano)

## English

[tsclientlib](https://github.com/ReSpeak/tsclientlib) is a Rust library, by Flakebi and the ReSpeak contributors, to write clients and bots that speak the TeamSpeak protocol. This fork starts from [Moepchi's](https://github.com/Moepchi/tsclientlib) `webspeak3` branch, which follows the newer servers, and adds six fixes found while using the library every day in a desktop voice client.

It is not a new library: names, API and examples are the original ones, described in [README.upstream.md](README.upstream.md).

### What this fork fixes

| Fix | What happened before | Commit |
|---|---|---|
| Pings and acks leave at once | A queued ping or ack waited for the next packet or timer, so the measured ping came out too high | [`96bb403`](https://github.com/iperuranio/tsclientlib/commit/96bb403) |
| A full send buffer loses one packet | Under a heavy upload the system can refuse a datagram (`ENOBUFS`, `WSAENOBUFS`), and that closed the whole connection | [`3c81281`](https://github.com/iperuranio/tsclientlib/commit/3c81281) |
| `p256` and `elliptic-curve` 0.14 | The previous versions pulled in a `crypto-bigint` with timing leaks ([RUSTSEC-2026-0387](https://rustsec.org/advisories/RUSTSEC-2026-0387.html)) | [`79a9503`](https://github.com/iperuranio/tsclientlib/commit/79a9503) |
| Identities with a short private key are read | DER drops leading zeros, so about one identity in 256 is written in fewer than 32 bytes and was not read back. Negative values are now refused | [`b0c87b6`](https://github.com/iperuranio/tsclientlib/commit/b0c87b6) |
| Private keys are wiped from memory | The copies made while reading a key stayed in memory after use | [`144486b`](https://github.com/iperuranio/tsclientlib/commit/144486b) |
| An unknown error ends its command | When the server answered with an error the library does not know, whoever had sent the command waited for ever. Now it gets a refusal | [`5b52e3b`](https://github.com/iperuranio/tsclientlib/commit/5b52e3b) |

The first one is proposed to Moepchi in [#1](https://github.com/Moepchi/tsclientlib/pull/1), still open; the others have not been proposed yet.

The API of `tsclientlib` stays the same. Code that uses `tsproto-types` directly sees the key types of `p256` 0.14.

### Use it

```toml
[dependencies]
tsclientlib = { git = "https://github.com/iperuranio/tsclientlib", branch = "main" }
```

For a program you ship, replace `branch` with `rev` and the commit you tested.

The `audio` feature, on by default, builds Opus. With CMake 4 or newer set `CMAKE_POLICY_VERSION_MINIMUM=3.5` in the environment, or the build of Opus stops.

### Branches

- `main`: the one to use. Moepchi's `webspeak3` at [`2e77949`](https://github.com/Moepchi/tsclientlib/commit/2e77949) plus the six fixes.
- `flush-queued-pings`, `udp-no-buffer`, `p256-0.14`, `scalar-padding`, `unread-error-answers`: the same fixes as they were made, each branch on top of the one before. They stay because programs may point to their commits.
- `master`, `develop`, `webspeak3`: copies of the original branches, never changed here.

### How it is kept

- A fix enters `main` as one commit, with a test wherever it can be tested without a server.
- Changes from upstream come in after they have been tried in the client that uses this fork, so `main` can be a few commits behind.
- Tests: `cargo test --workspace`. On 25 December 2026, on macOS with Rust 1.99.1, 110 out of 111 pass. The one that fails, `resolve_greenteaspeak_via_srv`, comes from upstream and asks a public server for an address that has since changed.
- Questions about the library itself belong to the original projects.

### License and credits

Apache 2.0 or MIT, at your choice, like the original: [LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT). The library is the work of Flakebi and the [ReSpeak](https://github.com/ReSpeak/tsclientlib) contributors, the `webspeak3` support of [Moepchi](https://github.com/Moepchi/tsclientlib). Only the six commits above were made here. TeamSpeak is a trademark of TeamSpeak Systems GmbH, which has no part in this project.

## Italiano

[tsclientlib](https://github.com/ReSpeak/tsclientlib) è una libreria in Rust, di Flakebi e dei collaboratori di ReSpeak, per scrivere client e bot che parlano il protocollo di TeamSpeak. Questa copia parte dal ramo `webspeak3` di [Moepchi](https://github.com/Moepchi/tsclientlib), che segue i server più recenti, e aggiunge sei correzioni nate usando la libreria ogni giorno in un client vocale per computer.

Non è una libreria nuova: nomi, API ed esempi sono quelli originali, descritti in [README.upstream.md](README.upstream.md) (in inglese).

### Cosa corregge

| Correzione | Cosa succedeva prima | Commit |
|---|---|---|
| Ping e conferme partono subito | Un ping o una conferma in coda aspettava il pacchetto o il timer successivo, quindi il ping misurato era troppo alto | [`96bb403`](https://github.com/iperuranio/tsclientlib/commit/96bb403) |
| Un buffer pieno perde un solo pacchetto | Con molto traffico in uscita il sistema può rifiutare un pacchetto (`ENOBUFS`, `WSAENOBUFS`), e questo chiudeva tutta la connessione | [`3c81281`](https://github.com/iperuranio/tsclientlib/commit/3c81281) |
| `p256` ed `elliptic-curve` 0.14 | Le versioni di prima usavano un `crypto-bigint` che lasciava trapelare informazioni dai tempi di calcolo ([RUSTSEC-2026-0387](https://rustsec.org/advisories/RUSTSEC-2026-0387.html)) | [`79a9503`](https://github.com/iperuranio/tsclientlib/commit/79a9503) |
| Le identità con chiave corta si leggono | DER toglie gli zeri iniziali: circa un'identità su 256 occupa meno di 32 byte e non veniva riletta. I valori negativi ora sono rifiutati | [`b0c87b6`](https://github.com/iperuranio/tsclientlib/commit/b0c87b6) |
| Le chiavi private si cancellano dalla memoria | Le copie fatte durante la lettura restavano in memoria dopo l'uso | [`144486b`](https://github.com/iperuranio/tsclientlib/commit/144486b) |
| Un errore sconosciuto chiude il suo comando | Se il server rispondeva con un errore che la libreria non conosce, chi aveva mandato il comando aspettava per sempre. Ora riceve un rifiuto | [`5b52e3b`](https://github.com/iperuranio/tsclientlib/commit/5b52e3b) |

La prima è proposta a Moepchi nella [#1](https://github.com/Moepchi/tsclientlib/pull/1), ancora aperta; le altre non sono ancora state proposte.

L'API di `tsclientlib` resta la stessa. Chi usa direttamente `tsproto-types` vede i tipi delle chiavi di `p256` 0.14.

### Come si usa

```toml
[dependencies]
tsclientlib = { git = "https://github.com/iperuranio/tsclientlib", branch = "main" }
```

In un programma che distribuisci, al posto di `branch` metti `rev` e il commit che hai provato.

La funzione `audio`, attiva di serie, costruisce Opus. Con CMake 4 o più recente imposta `CMAKE_POLICY_VERSION_MINIMUM=3.5` nell'ambiente, altrimenti la costruzione di Opus si ferma.

### Rami

- `main`: quello da usare. È `webspeak3` di Moepchi al commit [`2e77949`](https://github.com/Moepchi/tsclientlib/commit/2e77949) più le sei correzioni.
- `flush-queued-pings`, `udp-no-buffer`, `p256-0.14`, `scalar-padding`, `unread-error-answers`: le stesse correzioni come sono nate, ogni ramo sopra il precedente. Restano perché qualche programma può puntare ai loro commit.
- `master`, `develop`, `webspeak3`: copie dei rami originali, qui mai modificate.

### Come è mantenuta

- Una correzione entra in `main` come un solo commit, con un test ogni volta che si può provare senza un server.
- Le novità dell'originale entrano dopo essere state provate nel client che usa questa copia: `main` può quindi essere indietro di qualche commit.
- Test: `cargo test --workspace`. Il 25 dicembre 2026, su macOS con Rust 1.99.1, ne passano 110 su 111. Quello che non passa, `resolve_greenteaspeak_via_srv`, è dell'originale e chiede a un server pubblico un indirizzo che nel frattempo è cambiato.
- Le domande sulla libreria in sé vanno ai progetti originali.

### Licenza e autori

Apache 2.0 o MIT, a scelta, come l'originale: [LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT). La libreria è opera di Flakebi e dei collaboratori di [ReSpeak](https://github.com/ReSpeak/tsclientlib), il supporto `webspeak3` è di [Moepchi](https://github.com/Moepchi/tsclientlib). Qui sono nati solo i sei commit elencati. TeamSpeak è un marchio di TeamSpeak Systems GmbH, che non ha parte in questo progetto.

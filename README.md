# tsclientlib, maintained fork

[English](#english) | [Italiano](#italiano)

## English

[tsclientlib](https://github.com/ReSpeak/tsclientlib) is a Rust library, by Flakebi and the ReSpeak contributors, to write clients and bots that speak the TeamSpeak protocol. This fork starts from [Moepchi's](https://github.com/Moepchi/tsclientlib) `webspeak3` branch, which follows the newer servers, and adds thirteen fixes found while using the library every day in a desktop voice client.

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
| A ban list with a ban without an address is read | TeamSpeak sends an empty `ip` for a ban by name or by identity, and a regular expression for a rule over addresses. Both failed to parse as an address and the whole `notifybanlist` was thrown away. The address is now an optional string | [`72db351`](https://github.com/iperuranio/tsclientlib/commit/72db351) |
| The file dates of TeamSpeak 6 are read | They were read as seconds and failed as out of range, so `notifyfilelist` and `notifyfileinfo` were thrown away whole. The size of the number now says its unit, a file whose date makes no sense is kept without one, and `notifyfileinfo` may come without a path | [`a328b18`](https://github.com/iperuranio/tsclientlib/commit/a328b18) |
| A `clientdbfind` answer with database ids alone is read | TeamSpeak 6 answers with `cldbid` and nothing else. The unique id and the other fields were required, so the whole answer was thrown away. They are optional now | [`5cb4e15`](https://github.com/iperuranio/tsclientlib/commit/5cb4e15) |
| An edit of the server without a reason is read | TeamSpeak 6 sends some `notifyserveredited` without `reasonid`. The reason was required, so the change never reached the state of the server which the library keeps | [`85bf408`](https://github.com/iperuranio/tsclientlib/commit/85bf408) |
| A message which cannot be read is reported | It was thrown away with a warning which repeated the value at fault, and the application saw nothing: a list which never came looked like an empty one. A new `StreamItem::UnreadMessage` carries the name of the command and the field, never the content | [`d446cfd`](https://github.com/iperuranio/tsclientlib/commit/d446cfd) |
| A long list no longer ends the connection | A command of more than 40 kB in fragments, such as a list of a few hundred bans, ended the connection. Up to 2 MiB is read now, and a longer one is thrown away and told as `StreamItem::UnreadMessage` | [`826fffe`](https://github.com/iperuranio/tsclientlib/commit/826fffe) |
| A file transfer can be stopped on the server | `ftstop` wants the number the server gives to a transfer, and it was thrown away. `FileDownloadResult` and `FileUploadResult` carry it now, and a transfer refused for lack of a permission says which one | [`71888e2`](https://github.com/iperuranio/tsclientlib/commit/71888e2) |
| A refusal with an unknown code says what it was | The server's number and words were lost, and what it refused never ended: a file transfer waited for ever, a connection ran into its timeout. Both end at once now, and `StreamItem::UnknownError` carries the number and the words | [`72b1283`](https://github.com/iperuranio/tsclientlib/commit/72b1283) |
| The banner and the storage quota of a channel stay up to date | The banner was read and kept nowhere, and an edit of the quota was thrown away. The channel has both now, and they follow every edit | [`ca2f11f`](https://github.com/iperuranio/tsclientlib/commit/ca2f11f) |
| Warnings hold no content of a message | Some repeated a whole message, a value or an address, so a log of warnings could hold names, addresses and passwords. They tell the command, the field or the kind of packet | [`52466ef`](https://github.com/iperuranio/tsclientlib/commit/52466ef) |
| A message about a client or a channel the library does not know is reported | It was read and then dropped with a warning alone. It is told as `UnreadMessage` now, with what was missing | [`c6ceebc`](https://github.com/iperuranio/tsclientlib/commit/c6ceebc) |
| A lost connection is made again at once | Every try waited ten seconds, the first included, and a name that did not resolve ended it all. A lost connection is tried again at once, then after 1 second and every 2, and every 10 after five minutes; it ends only on what the server answers. On a connection that is up, a packet the system has no way for is lost, not the end of it. Who had moved to another room is taken back to it | [`d3e3664`](https://github.com/iperuranio/tsclientlib/commit/d3e3664) |

The first one is proposed to Moepchi in [#1](https://github.com/Moepchi/tsclientlib/pull/1), still open; the others have not been proposed yet.

The names of the `tsclientlib` API stay the same; a few fields were added or became optional, as the table says. Code that uses `tsproto-types` directly sees the key types of `p256` 0.14.

### Use it

```toml
[dependencies]
tsclientlib = { git = "https://github.com/iperuranio/tsclientlib", branch = "main" }
```

For a program you ship, replace `branch` with `rev` and the commit you tested.

The `audio` feature, on by default, builds Opus. With CMake 4 or newer set `CMAKE_POLICY_VERSION_MINIMUM=3.5` in the environment, or the build of Opus stops.

### Branches

- `main`: the one to use. Moepchi's `webspeak3` at [`2e77949`](https://github.com/Moepchi/tsclientlib/commit/2e77949) plus the thirteen fixes.
- `flush-queued-pings`, `udp-no-buffer`, `p256-0.14`, `scalar-padding`, `unread-error-answers`, `banlist-empty-address`, `file-dates`, `dbfind-ids-only`, `serveredited-without-reason`, `unread-messages`, `long-answers`, `transfer-numbers`: the same fixes as they were made, each branch on top of the one before. They stay because programs may point to their commits.
- `master`, `develop`, `webspeak3`: copies of the original branches, never changed here.

### How it is kept

- A fix enters `main` as one commit, with a test wherever it can be tested without a server.
- Changes from upstream come in after they have been tried in the client that uses this fork, so `main` can be a few commits behind.
- Tests: `cargo test --workspace`. On 31 December 2026, on Debian with Rust 1.99.1, 149 out of 150 pass. The one that fails, `resolve_greenteaspeak_via_srv`, comes from upstream and asks a public server for an address that has since changed.
- Questions about the library itself belong to the original projects.

### License and credits

Apache 2.0 or MIT, at your choice, like the original: [LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT). The library is the work of Flakebi and the [ReSpeak](https://github.com/ReSpeak/tsclientlib) contributors, the `webspeak3` support of [Moepchi](https://github.com/Moepchi/tsclientlib). Only the thirteen commits above were made here. TeamSpeak is a trademark of TeamSpeak Systems GmbH, which has no part in this project.

## Italiano

[tsclientlib](https://github.com/ReSpeak/tsclientlib) è una libreria in Rust, di Flakebi e dei collaboratori di ReSpeak, per scrivere client e bot che parlano il protocollo di TeamSpeak. Questa copia parte dal ramo `webspeak3` di [Moepchi](https://github.com/Moepchi/tsclientlib), che segue i server più recenti, e aggiunge tredici correzioni nate usando la libreria ogni giorno in un client vocale per computer.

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
| Si legge una lista dei ban con un ban senza indirizzo | TeamSpeak manda un `ip` vuoto per un ban per nome o per identità, e un'espressione regolare per una regola sugli indirizzi. Entrambi fallivano come indirizzo e tutto il `notifybanlist` veniva scartato. L'indirizzo ora è una stringa facoltativa | [`72db351`](https://github.com/iperuranio/tsclientlib/commit/72db351) |
| Si leggono le date dei file di TeamSpeak 6 | Venivano lette come secondi e fallivano come fuori intervallo, quindi `notifyfilelist` e `notifyfileinfo` venivano scartati per intero. Ora la grandezza del numero dice la sua unità, un file con una data senza senso resta senza data, e `notifyfileinfo` può arrivare senza percorso | [`a328b18`](https://github.com/iperuranio/tsclientlib/commit/a328b18) |
| Si legge una risposta di `clientdbfind` con i soli id del database | TeamSpeak 6 risponde con `cldbid` e nient'altro. L'id univoco e gli altri campi erano obbligatori, quindi tutta la risposta veniva scartata. Ora sono facoltativi | [`5cb4e15`](https://github.com/iperuranio/tsclientlib/commit/5cb4e15) |
| Si legge una modifica del server senza motivo | TeamSpeak 6 manda alcuni `notifyserveredited` senza `reasonid`. Il motivo era obbligatorio, quindi la modifica non arrivava mai allo stato del server che la libreria tiene | [`85bf408`](https://github.com/iperuranio/tsclientlib/commit/85bf408) |
| Un messaggio illeggibile viene segnalato | Veniva scartato con un avviso che ripeteva il valore sbagliato, e l'applicazione non vedeva nulla: una lista che non arrivava mai sembrava vuota. Un nuovo `StreamItem::UnreadMessage` porta il nome del comando e il campo, mai il contenuto | [`d446cfd`](https://github.com/iperuranio/tsclientlib/commit/d446cfd) |
| Una lista lunga non chiude più la connessione | Un comando di più di 40 kB a frammenti, come una lista di qualche centinaio di ban, chiudeva la connessione. Ora si legge fino a 2 MiB, e uno più lungo viene scartato e segnalato come `StreamItem::UnreadMessage` | [`826fffe`](https://github.com/iperuranio/tsclientlib/commit/826fffe) |
| Un trasferimento di file si può fermare sul server | `ftstop` vuole il numero che il server dà al trasferimento, e veniva scartato. Ora sta in `FileDownloadResult` e `FileUploadResult`, e un trasferimento rifiutato per un permesso mancante dice quale | [`71888e2`](https://github.com/iperuranio/tsclientlib/commit/71888e2) |
| Un rifiuto con un codice sconosciuto dice cos'era | Il numero e le parole del server si perdevano, e ciò che veniva rifiutato non finiva mai: un trasferimento di file aspettava per sempre, una connessione arrivava al suo tempo massimo. Ora entrambi finiscono subito, e `StreamItem::UnknownError` porta il numero e le parole | [`72b1283`](https://github.com/iperuranio/tsclientlib/commit/72b1283) |
| Il banner e lo spazio di una stanza restano aggiornati | Il banner veniva letto e non conservato, e una modifica dello spazio veniva scartata. Ora la stanza ha entrambi, e seguono ogni modifica | [`ca2f11f`](https://github.com/iperuranio/tsclientlib/commit/ca2f11f) |
| Gli avvisi non contengono i messaggi | Alcuni ripetevano un messaggio intero, un valore o un indirizzo, quindi un registro di avvisi poteva contenere nomi, indirizzi e password. Ora dicono il comando, il campo o il tipo di pacchetto | [`52466ef`](https://github.com/iperuranio/tsclientlib/commit/52466ef) |
| Un messaggio su un client o una stanza che la libreria non conosce viene segnalato | Veniva letto e poi scartato con il solo avviso. Ora arriva come `UnreadMessage`, con ciò che mancava | [`c6ceebc`](https://github.com/iperuranio/tsclientlib/commit/c6ceebc) |
| Una connessione caduta si riprende subito | Ogni tentativo aspettava dieci secondi, il primo compreso, e un nome che non si risolveva chiudeva tutto. Ora si riprova subito, poi dopo 1 secondo e ogni 2, e ogni 10 dopo cinque minuti; finisce solo per ciò che risponde il server. A connessione attiva, un pacchetto per cui il sistema non ha una strada è perso, e non la chiude. Chi si era spostato in un'altra stanza ci torna | [`d3e3664`](https://github.com/iperuranio/tsclientlib/commit/d3e3664) |

La prima è proposta a Moepchi nella [#1](https://github.com/Moepchi/tsclientlib/pull/1), ancora aperta; le altre non sono ancora state proposte.

I nomi dell'API di `tsclientlib` restano gli stessi; qualche campo è stato aggiunto o è diventato facoltativo, come dice la tabella. Chi usa direttamente `tsproto-types` vede i tipi delle chiavi di `p256` 0.14.

### Come si usa

```toml
[dependencies]
tsclientlib = { git = "https://github.com/iperuranio/tsclientlib", branch = "main" }
```

In un programma che distribuisci, al posto di `branch` metti `rev` e il commit che hai provato.

La funzione `audio`, attiva di serie, costruisce Opus. Con CMake 4 o più recente imposta `CMAKE_POLICY_VERSION_MINIMUM=3.5` nell'ambiente, altrimenti la costruzione di Opus si ferma.

### Rami

- `main`: quello da usare. È `webspeak3` di Moepchi al commit [`2e77949`](https://github.com/Moepchi/tsclientlib/commit/2e77949) più le tredici correzioni.
- `flush-queued-pings`, `udp-no-buffer`, `p256-0.14`, `scalar-padding`, `unread-error-answers`, `banlist-empty-address`, `file-dates`, `dbfind-ids-only`, `serveredited-without-reason`, `unread-messages`, `long-answers`, `transfer-numbers`: le stesse correzioni come sono nate, ogni ramo sopra il precedente. Restano perché qualche programma può puntare ai loro commit.
- `master`, `develop`, `webspeak3`: copie dei rami originali, qui mai modificate.

### Come è mantenuta

- Una correzione entra in `main` come un solo commit, con un test ogni volta che si può provare senza un server.
- Le novità dell'originale entrano dopo essere state provate nel client che usa questa copia: `main` può quindi essere indietro di qualche commit.
- Test: `cargo test --workspace`. Il 31 dicembre 2026, su Debian con Rust 1.99.1, ne passano 149 su 150. Quello che non passa, `resolve_greenteaspeak_via_srv`, è dell'originale e chiede a un server pubblico un indirizzo che nel frattempo è cambiato.
- Le domande sulla libreria in sé vanno ai progetti originali.

### Licenza e autori

Apache 2.0 o MIT, a scelta, come l'originale: [LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT). La libreria è opera di Flakebi e dei collaboratori di [ReSpeak](https://github.com/ReSpeak/tsclientlib), il supporto `webspeak3` è di [Moepchi](https://github.com/Moepchi/tsclientlib). Qui sono nati solo i tredici commit elencati. TeamSpeak è un marchio di TeamSpeak Systems GmbH, che non ha parte in questo progetto.

# Local routes

Local routes send selected path prefixes of your app's traffic to services running on your machine, while everything else keeps going to its real destination. The app under test does not change: it still calls the same URLs, and Beholder forwards the matching requests during a capture.

## Connect services

1. Open the **Routes** view and press **Connect services**, or run **Connect services** from the command palette
2. Beholder looks for a local stack at `http://localhost:8090`. Choose one of the environments it lists and press **Connect**
3. Turn on the routes you want. Every newly connected route starts off
4. Start a capture and use your app

Each environment shows how many of its targets are running. You can connect an environment whose services are stopped and start them later. Connecting an environment removes the other files listed by the same local stack, because environments can share the same paths; files that stack does not list stay configured.

If nothing answers, enter the address of your local stack and press **Try again**. The last address used is remembered.

If you already have a route file, press **Choose file…** instead. The file is validated first and added only if it can be used.

**Remove** on a file group drops that file from the configuration and turns its routes off. The file itself is not deleted.

## Route file

A route file is a JSON document:

```json
{
  "version": 1,
  "name": "local stack",
  "routes": [
    {
      "id": "orders",
      "match": { "pathPrefix": "/v1/orders", "host": "api.example.com" },
      "target": "http://127.0.0.1:10100",
      "stripPrefix": true,
      "health": "/health"
    }
  ]
}
```

| Field | Required | Meaning |
| --- | --- | --- |
| `version` | yes | Must be `1`. Any other value is rejected with `unsupported route file version <n> (supported: 1)` |
| `name` | yes | Title of the file in the Routes view |
| `routes[].id` | yes | Unique inside the file |
| `routes[].match.pathPrefix` | yes | Path prefix to match, starting with `/` |
| `routes[].match.host` | no | Only match requests to this host. Without it, the prefix matches on any host |
| `routes[].target` | yes | Local service, as `http://127.0.0.1:<port>` or `http://localhost:<port>` |
| `routes[].stripPrefix` | no | Remove the prefix before forwarding. Defaults to `true` |
| `routes[].health` | no | Path probed to check that the service is running, such as `/health`. Defaults to `/` |

## Local targets only

A target in a route file must be `http://` with host `127.0.0.1` or `localhost` and an explicit port, without a path or query. Any other target rejects the file.

The only exception is a connection made from a validated share link, described in [Join a shared environment](#join-a-shared-environment). It is not a route file, it cannot be written into one, and it accepts only a literal private IPv4 address on your local network or a Cockpit internet link. Nothing else ever forwards traffic to a remote host.

Requests reach your service with every header and the body unchanged, including `Authorization`. Only enable routes that point at services you trust.

## Join a shared environment

A teammate can share a slot of their local stack from Cockpit and send you one link: `http://<private-ipv4>:<port>/<token>` on the local network, or `https://<name>.trycloudflare.com/<token>` over the internet. While you are joined, your app's requests to the services of that environment go to your teammate's machine instead of their real destination.

1. Press **Connect services** in the **Routes** view and choose **From a teammate**, or run **Join shared environment** from the command palette
2. Paste the link. As soon as it is valid Beholder asks the sharing machine for its description and replaces the field with a card: the environment name, who shares it, when it ends, and its services (green when running, grey when not). **Change** goes back to the field. Choose a country when the environment offers more than one
3. Press **Join**. **Join** is enabled only with a valid preview
4. The host approves you in Cockpit. Until then the dialog shows `Waiting for` followed by the host name and `to approve` and a 6 digit code in three pairs: tell your teammate the code so they know the request is yours. **Cancel** withdraws it. The request expires after 10 minutes
5. Start a capture and use your app

If the host does not approve you, the dialog says so with **Try again**, or **Ask for a new link** when the host refused. Closing the dialog withdraws a pending request.

Every request to the share carries a key that identifies this device. Beholder creates it once and keeps it in `config.toml`; it is never shown and never leaves your machine except to the share you join. The code is derived from that key and the share, so the host can compare it with what you read out.

Only one environment can be joined at a time. While you are joined, **From a teammate** offers **Leave** instead of the field.

### What is sent

Requests whose path matches a service of the environment are forwarded to `<link><basePath><original path>`, with the method, body, query string and every header unchanged, including `Authorization`. The path is not stripped by Beholder: the gateway of the environment receives the same path as the real API gateway and removes the prefix itself. The scheme, authority and `Host` header come from the link.

Every request to the environment, including the periodic checks, also carries `Beholder-Client-Id`, a random id created once on this machine and stored next to `config.toml`, and `Beholder-Client`, the name of this machine. They only let the sharing side show who is connected, and the gateway does not pass them on to the services.

### Limits

- The link is plain HTTP on the local network. Anyone who can read that network's traffic can read the token and your requests, including sign-in headers. Join only on a network you trust
- Only a literal private IPv4 address is accepted (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), with an explicit port. Names, IPv6, public addresses, redirects and the system proxy are never used
- WebSocket connections to the services of the environment are refused, not sent to their real destination
- The link contains the credential. Beholder never logs it, never includes it in an error, a captured request or an export, and shows only a masked form such as `192.168.0.217:11900 · …a1b2`. It is stored in `config.toml`, so treat that file as private while you are joined

### Precedence

A matching service of the environment always wins over a local route: while you are joined and the environment is switched on, a request that matches one of its services goes to the environment and is never sent to its real destination, whatever local routes you have enabled. Local routes whose prefix is the same as, or inside, a prefix of the environment are shown as **Overridden by the shared environment**. Requests that match no service of the environment behave as before. Matching ignores case, ends at a segment boundary and the longest prefix wins.

### States

Beholder asks the sharing machine for its description every 15 seconds while joined, and again before a capture starts. Each request times out after 3 seconds.

| State | When | What happens to your requests |
| --- | --- | --- |
| **Joined** | The environment answers | They go to the environment |
| **Not reachable** | No connection, a timeout, an unexpected answer or an invalid description | They fail with `502 Bad Gateway`, like a local target that is down, and are never sent to their real destination. Beholder keeps retrying. When the last known end time passes, the share ends |
| **Denied** | The host did not approve you, removed you, or the request expired | They fail with `502 Bad Gateway` and are never sent to their real destination, also after a restart. Use **Paste a new link** or **Remove** |
| **Ended** | The environment expired, was stopped, or the link was replaced | They behave as if the environment did not exist: they go to a matching local route or to their real destination |

If Beholder starts with a saved link and the sharing machine does not answer, it keeps the last description it received on this machine, without the link, and holds those services as **Not reachable** until the first contact, so their requests fail instead of going to their real destination. When there is no saved description, for example a link pasted into `config.toml` by hand, the routes are unknown until the first contact: the share shows **Routes unknown until the first contact** and nothing can be held back yet.

An ended or denied share stays in the Routes view with **Remove** and **Paste a new link**. The countdown uses the clock of the sharing machine, taken from the answer, not the clock of this machine.

While an environment is switched on, the command bar shows a `Shared · <name>` chip, in a warning tone while it cannot be reached, so it is clear during a capture that traffic goes to a teammate's machine. It turns grey and reads `Shared · not connected` once you were removed.

### The shared group

One compact row sits at the top of the Routes view with the name, who shares it, the time left (and a muted `over the internet` when the link is a tunnel), a chip with the number of services running (hover for the list), a single switch for the whole environment, and **Leave**. Health comes from `GET <link><basePath><pathPrefix><health>`, or the prefix itself when the service has no `health` path. A service is running when the gateway answers and does not report that the service is down.

## Manual configuration

**Connect services**, **Choose file…** and **Remove** only edit the `files` list shown here, so you can also manage it by hand. The joined environment lives in its own `[share]` section, see [Configuration](/config/#shared-environment).

```toml
[routes]
files = ["/abs/path/routes.json"]
```

The default is an empty list. A newly created `config.toml` already contains the section; a file created by an earlier version may not. Edit the `files` value if the section exists, and add the section only if it is missing.

The app applies changes without a restart. When it writes the file, it changes only the settings that differ, so your unknown keys and the comments around unchanged settings are kept. Comments attached to a setting that is removed, or placed inside a list that changes, are not kept. The file is replaced atomically. A `config.toml` that cannot be parsed is never overwritten: the error is shown instead.

Files are read when the file list changes, when a capture starts, and when you press **Reload** in the Routes view. A file that cannot be read or parsed is listed with its error, contributes no routes, and does not block the capture.

## Discovery

A local stack tells Beholder which route files it has by answering `GET <base>/.well-known/beholder-routes`:

```json
{
  "version": 1,
  "name": "local stack",
  "files": [
    {
      "id": "dev",
      "label": "Dev",
      "path": "/abs/path/routes-dev.json",
      "hint": "make dev"
    }
  ]
}
```

| Field | Required | Meaning |
| --- | --- | --- |
| `version` | yes | Must be `1`. Any other value is rejected with `unsupported discovery version <n> (supported: 1)` |
| `name` | yes | Name of the local stack |
| `files` | yes | Non-empty list of route files |
| `files[].id` | yes | Unique inside the document |
| `files[].label` | yes | Name of the environment |
| `files[].path` | yes | Absolute path of a route file on this machine, ending in `.json` |
| `files[].hint` | no | How to start the environment, shown when none of its services are running. A hint that starts with `make `, `npm `, `docker ` or `./` is shown as a command; any other hint is shown as plain text |

### Discovery safety

- The base address must be `http://localhost:<port>` or `http://127.0.0.1:<port>`, with an optional trailing slash. Nothing else is queried
- Redirects are not followed and the system proxy is not used
- The request times out after 2 seconds and the response is limited to 64 KiB
- Every listed file goes through the same validation as a manually configured one. A file that fails is shown with its error and cannot be selected
- Discovery only reads. Configuration changes when you press **Connect**

## Matching and rewriting

- A route matches when it is enabled, its `host` (if present) equals the request host ignoring case, and the path starts with `pathPrefix` ignoring case, ending at a segment boundary. `/v1/orders` matches `/v1/orders/42` and `/v1/orders?page=2`, but not `/v1/ordersX`
- When several routes match, the longest `pathPrefix` wins
- The scheme, authority, and `Host` header come from `target`. The query string is preserved
- With `stripPrefix`, `/v1/orders/api/items?x=1` is forwarded as `/api/items?x=1`. An empty remainder becomes `/`
- Requests that match no route behave exactly as without this feature

## The Routes view

The header offers **Connect services** and **Choose file…**, and each file group has **Reload** and **Remove**.

Every route starts disabled. Toggles are remembered between sessions and apply to the next request without restarting the capture. **Enable all** and **Disable all** change every route at once; the command palette also offers **Disable all routes**.

Only one route per host and path prefix can be enabled, for example when two files describe two environments. Enabling a route disables the one with the same match, and **Enable all** keeps the route already enabled, or the first listed one.

Each route shows one status:

| Status | Meaning |
| --- | --- |
| **Ready** | The route is disabled and its target answered HTTP |
| **Not running** | The route is disabled and its target did not answer HTTP |
| **Checking** | The target has not been probed yet |
| **Healthy** | The route is enabled and its target answered HTTP |
| **Unreachable** | The route is enabled and its target did not answer HTTP within 2 seconds |

### Route health

Beholder sends `GET <target><health>` to each route, or `GET <target>/` when the route has no `health` path. Any HTTP response counts as running, whatever its status, so a service that answers `404` or `500` is running. A refused connection, no response within 2 seconds, or a connection closed without a response counts as not running, which catches a service that accepts connections but hangs. Redirects are not followed, the system proxy is not used, the response body is not read, and all routes are probed in parallel. The running counts in the connect wizard use the same check.

Health is checked every 5 seconds while the Routes view is visible or at least one route is enabled. When a route is enabled, the command bar shows a `Local n/total` chip that turns red if an enabled target is unreachable.

## Routed requests

The request list keeps the original URL, host, and path, and marks routed requests with a `local` tag. The detail pane shows the route id and target, and the **Local only** filter hides everything else.

## Mocks

A mock makes Beholder answer a request itself, for a case the real service cannot produce on demand. Agents manage mocks through the [agent bridge](./agent-bridge.md) once `mocks` is in `[agent].controls`:

```json
{
  "id": "complementary-order",
  "method": "POST",
  "path": "/edb-02/v1/orders/getOrderTracking",
  "body_contains": "7110312371",
  "status": 200,
  "body": { "orders": [{ "status": "Criado", "deliveryDate": "{{today+1}}" }] }
}
```

| Field | Meaning |
| --- | --- |
| `id` | 1 to 64 lowercase letters, digits or dashes. Setting a mock with an existing id replaces it |
| `method` | HTTP method |
| `path` | Request path without the query. `*` matches any text. Letter case is ignored |
| `query` | Optional. Names and exact values that the query must carry, such as `{ "page": "2" }`. Other names in the query are ignored |
| `host` | Optional. A host name, or `*.example.com` for its subdomains. Without it the mock matches every host |
| `body_contains` | Optional. The mock only answers requests whose body holds this text, such as a client id |
| `status` | Optional, 200 to 599. Default 200 |
| `body` | The JSON object to answer with, at most 1 MiB |
| `lost` | Optional. `true` drops the connection instead of answering |
| `then` | Optional. Up to 20 answers for the requests after the first one, each with its own `status`, `body` and `lost`. The last one repeats |
| `enabled` | Optional. `false` saves the mock turned off. Default `true` |

This mock fails once and then recovers, to test a retry:

```json
{
  "id": "orders-recover",
  "method": "GET",
  "path": "/edb-02/v1/orders",
  "status": 500,
  "body": {},
  "then": [{ "body": { "orders": [] } }]
}
```

In `body`, `{{today}}`, `{{today+1}}` and `{{today-7}}` become dates as `YYYY-MM-DD` in the time zone of the computer, so a mock that depends on the date keeps working on later days.

- A request that matches no mock goes on as before, to its route or its real destination
- Mocks win over routes. When several mocks match, one with `body_contains` wins over one without it, then the one that names more of the query, and then the oldest
- The answer carries `content-type: application/json` and an `x-beholder-mock` header with the id. In the request list the exchange shows `mock:<id>` as its route
- `beholder_mocks` lists each mock with the number of requests it answered
- `beholder_mock_enable` turns one mock on or off and keeps its definition. A mock that is off answers nothing
- Mocks and their on or off state are saved in `mocks.json`, in the folder that holds `config.toml`, and loaded when Beholder starts. The file holds the answers in plain text. There are at most 100 mocks
- Mocks do not answer WebSocket upgrades, hosts that are not intercepted, or requests that the Lab guard blocks. They cannot be changed during a Lab run

## Limitations

- WebSocket connections that match an enabled route are refused with `502 Bad Gateway`, not routed to local services and not sent to their real destination
- Hosts listed in `proxy.tls_bypass_hosts` are not intercepted, so they are never routed
- Metro traffic relayed by the Metro pass-through is never routed
- If an enabled target is down, the app receives `502 Bad Gateway` and the request is listed as failed with the connection error
- A request that matches an enabled route is never sent to its real destination: if the target cannot be used, the app receives `502 Bad Gateway` and the request is listed as failed with `route target is invalid, request was not sent`
- Routes cannot rewrite headers or bodies. To answer a request with fixed data, use a [mock](#mocks)

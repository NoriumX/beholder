# Test data

A test needs to know what the app will receive. With test data, Beholder answers in place of your servers, so the app always finds the same clients, orders and prices. The answers live in files inside your Lab folder, next to the tests that depend on them.

There are two kinds of file:

- **The base** holds one answer per request, for an app where everything works
- **A state** holds only what is different from the base, such as a client with no orders. When a service changes, you fix its answer once, in the base

## Start

1. Choose a Lab folder in the **Lab** view
2. Open **Data** and name the servers your app calls. Beholder lists the ones it saw in the current capture
3. Press **Use on this phone** during a capture and move through your app
4. Beholder lists every request that has no answer yet. Press **Add answer** and write what the service returns

Repeat until the list is empty. That is your base.

## Create a state

1. Press **New state** and name it after what the user sees, such as `No orders`
2. Choose the request that changes
3. Choose what should happen:

| Option | What the app receives |
| --- | --- |
| **Answers normally** | The answer of the base |
| **Comes back empty** | The answer of the base with its lists empty |
| **Fails, then recovers** | A 500 for the first request, then the answer of the base |
| **Loses the connection** | Nothing. Beholder closes the connection |
| **Something else** | The status and JSON you write |

**Add next answer** makes later requests receive something different. The last answer repeats. Changes are not written until you press **Save**.

## While a state is in use

- A request with an answer never reaches the real server
- A request without an answer goes to its [local service](./routes.md) when that route is on. If there is none, the app gets a 501 and the request appears in the list. It is never sent to the real server
- Servers you did not name keep working as before
- [Mocks](./routes.md#mocks) managed by agents are not used
- Saving a change updates the phone at once. The changed answer starts again from its first request, and the others keep their place
- Stopping the capture, or moving it to another phone, stops using the data

Beholder cannot answer for a server whose traffic it does not read, such as one that is skipped in **Hosts**. Those connections are refused and listed.

The data applies to the phone that is being captured from the toolbar. Lab runs do not load it yet.

## Files

```
data/
  base.toml
  states/
    no-orders.toml
    orders-recover.toml
```

```toml
# data/base.toml
hosts = ["api.example.com"]

[[answers]]
id = "orders"
method = "GET"
path = "/v1/orders"
json = '''
[
  { "id": 7001, "delivery": "{{today+1}}", "note": null }
]
'''
```

```toml
# data/states/orders-recover.toml
title = "Orders fail, then recover"
group = "Orders"
about = "The first request fails. Retry brings the orders back."

[[answers]]
id = "orders"
status = 500
json = "{}"

[[answers.then]]
base = true
```

The name of a state is its file name, with lowercase letters, digits and dashes.

| Field | Meaning |
| --- | --- |
| `id` | Names the answer. In a state, the id of a base answer replaces that answer, and `method` and `path` can be left out. A new id adds an answer |
| `method`, `path` | The request. `*` in the path matches any text |
| `query` | Optional. Names and exact values that the query must carry, such as `{ page = "2" }` |
| `host` | Optional. Limits the answer to one server |
| `body_contains` | Optional. Answers only requests whose body holds this text |
| `status` | 200 to 599. Default 200 |
| `json` | The body, as JSON |
| `lost` | `true` closes the connection instead of answering |
| `then` | Up to 20 answers for the requests after the first. `base = true` repeats the answer of the base |
| `enabled` | `false` turns the answer off |

If a state sets `status`, `json`, `lost` or `then`, those four replace the ones of the base together.

In `json`, `{{today}}`, `{{today+1}}` and `{{today-7}}` become dates as `YYYY-MM-DD` in the time zone of the computer.

You can edit the files by hand. Beholder keeps your comments when it saves, names the file and the answer when something is wrong, and offers **Load again** when the files changed after a phone started using them.

## Keep it useful

- Write data by hand or with made-up values. Do not paste a real response with names, phones or tokens: these files go into your repository
- Do not copy the rules of the service into the data. If an answer has to be calculated, such as the total of a cart, use a [local service](./routes.md)
- Change one thing per state, so a failing test points to its cause

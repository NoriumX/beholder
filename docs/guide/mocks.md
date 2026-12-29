# Mocks

A mock makes Beholder answer one request instead of the real server. Use it to see how your app behaves with an empty list, an error or no connection. Every other request keeps going to its [route](./routes.md) or its real server.

## Mock a request

1. Start the capture and use your app, so that the request appears in **Requests**
2. Select it and press **Mock**. The context menu of the row has the same option
3. Choose what your app gets:

| Option | Your app gets |
| --- | --- |
| **Your answer** | The JSON and status you write. It starts as a copy of the real answer |
| **Empty** | The same answer with every list empty |
| **Error** | The error you choose, once and then a good answer, or every time |
| **No connection** | Nothing. Beholder cuts the connection |

4. Press **Turn on** and repeat the action in your app

**Format** puts the JSON in order, with one value per line.

**When?** appears if the request carries an id or parameters. Choose whether the mock answers only that one, any id, or only those parameters. **More conditions** changes the path, the server, or asks for a text in the request body. For GraphQL, Beholder fills that text with the name of the operation, so other operations are not affected.

## Choose the devices

A mock answers every device unless you choose some under **Which devices?**. Emulators are saved by name, so the mock still finds its emulator after a restart. Phones are saved by serial.

A mock for one device wins over a mock for all of them, so you can keep a normal answer everywhere and an error on a single emulator. Each device goes through the answers on its own: an error that happens once happens once on each device.

## See and change your mocks

**Mocks** lists them in a table. Arrange it by service, group or device, and press the name of a section to close it.

- The switch turns one on or off, and **Turn all off** sends your app back to the real server
- The pencil edits a mock, the next button duplicates it and the bin deletes it. Pressing the row also edits it
- Select several to turn them on or off, move them to a group or delete them together
- Under **By group**, the switch of a group turns all its mocks on or off. Use a group for each situation you want to see, such as a new customer
- The arrow next to the times used makes an error that already happened happen once more
- **New mock** creates one without a captured request. Paste the full URL or write the path

Requests answered by a mock show a `mock` tag in **Requests**. While any mock is on, the top bar shows how many, and pressing it opens **Mocks**.

You can keep several mocks for the same request, such as one empty and one with an error. Turning one on turns off the other for the same devices.

Mocks stay after you close Beholder. They only work while you capture, and cannot change during a Lab run.

## Mocks from an agent

Agents manage the same mocks through the [agent bridge](./agent-bridge.md) once `mocks` is in `[agent].controls`:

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
| `delay_ms` | Optional delay before a reply or connection loss from 0 to 60000 ms. Each response has its own delay. |
| `then` | Optional. Up to 20 answers for the requests after the first one, each with its own `status`, `body`, `delay_ms` and `lost`. The last one repeats |
| `devices` | Optional. Up to 50 emulator names or serials. Without it the mock answers every device |
| `group` | Optional. The group that holds the mock in the app, at most 128 characters |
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

- Mocks win over routes. When several mocks match, one with `devices` wins over one without it, then one with `body_contains` wins over one without it, then the one that names more of the query, and then the oldest
- The answer carries `content-type: application/json` and an `x-beholder-mock` header with the id
- `beholder_mocks` lists each mock with the number of requests it answered
- `beholder_mock_enable` turns one mock on or off and keeps its definition. A mock that is off answers nothing. Turning it on starts its answers from the first one, and turns off another mock for the same request and devices
- Mocks and their on or off state are saved in `mocks.json`, in the folder that holds `config.toml`, and loaded when Beholder starts. The file holds the answers in plain text. There are at most 100 mocks
- Mocks do not answer WebSocket upgrades or hosts that are not intercepted
- During a Lab run, only the mocks of its environment answer. A mock you left on for something else does not. They answer before the Lab guard, so an order with a mock gets its answer and never leaves this computer. An order without one is still blocked
- Mocks cannot be changed during a Lab run

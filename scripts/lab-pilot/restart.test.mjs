import { randomUUID } from "node:crypto";
import { expect, it, vi } from "vitest";
import { receiver } from "./receiver.mjs";
import { restoreReceiver } from "./restart.mjs";

function checkpoint() {
  const run = randomUUID(), instanceId = randomUUID();
  const message = { run, orderId: "demo-42", receiptId: randomUUID() };
  const item = JSON.stringify(message);
  const command = vi.fn().mockResolvedValue(JSON.stringify({ run, instanceId, environment: "east", item }));
  const orders = {
    read: vi.fn().mockResolvedValue({ ...message, rows: 1, cancelled: false }),
    insert: vi.fn().mockResolvedValue(0),
  };
  const queue = {
    head: vi.fn().mockResolvedValue(item), acknowledge: vi.fn(),
    read: vi.fn().mockResolvedValue({ enqueued: 1, pending: 1, acknowledged: 0 }),
  };
  return { message, item, orders, queue, command, instanceId };
}

it("restores a receipt only for the interrupted run and refuses a second submission", async ({ onTestFinished }) => {
  const { message, item, orders, queue, command, instanceId } = checkpoint();
  const { restored, recovery } = await restoreReceiver(orders, queue, command, "east", instanceId);
  expect(queue.acknowledge).toHaveBeenCalledExactlyOnceWith(message.run, item, 0, undefined, undefined);
  expect(recovery).toMatchObject({ previousInstanceId: instanceId, recoveryWrites: 0, externalQueue: { pending: 1 } });
  const server = await receiver(undefined, "east", undefined, { restored });
  onTestFinished(() => server.close());
  const base = server.routes.routes[0].target + "/.well-known/beholder-lab/simulate";
  const headers = { "x-beholder-lab-run": message.run };
  const reply = await fetch(base + "/status", { headers });
  expect(reply.headers.get("x-beholder-lab-receipt")).toBe(message.receiptId);
  expect(await reply.json()).toEqual({ orderId: message.orderId, committed: true });
  expect(await (await fetch(base, { headers })).json()).toMatchObject({ accepted: 1, receiptId: message.receiptId });
  expect((await fetch(base, { headers, method: "POST" })).status).toBe(409);
  expect((await fetch(base + "/cancel", { headers, method: "POST" })).status).toBe(409);
  expect((await fetch(base + "/status", { headers: { "x-beholder-lab-run": randomUUID() } })).status).toBe(403);
});

it("keeps the queue untouched for stale, foreign or already acknowledged checkpoints", async () => {
  const { orders, queue, command, instanceId } = checkpoint();
  const restore = (name, id) => restoreReceiver(orders, queue, command, name, id);
  await expect(restore("east", randomUUID())).rejects.toThrow("checkpoint");
  await expect(restore("west", instanceId)).rejects.toThrow("checkpoint");
  command.mockResolvedValueOnce(null);
  await expect(restore("east", instanceId)).rejects.toThrow("checkpoint");
  queue.read.mockResolvedValue({ pending: 0, enqueued: 1, acknowledged: 1 });
  await expect(restore("east", instanceId)).rejects.toThrow("unacknowledged");
  expect(queue.acknowledge).not.toHaveBeenCalled();
  expect(orders.insert).not.toHaveBeenCalled();
});

async function acknowledged() {
  const { message, orders, queue, command, instanceId } = checkpoint();
  const ackInstanceId = randomUUID();
  await restoreReceiver(orders, queue, command, "east", instanceId, { checkpointId: ackInstanceId });
  const [, , writes, , saved] = queue.acknowledge.mock.lastCall;
  const proof = { ...saved, recoveryWrites: writes };
  queue.checkpoint = vi.fn().mockResolvedValue(proof);
  queue.head.mockResolvedValue(null);
  queue.read.mockResolvedValue({ pending: 0, enqueued: 1, acknowledged: 1, retryWrites: null, retryAfterMs: null });
  const restore = () => restoreReceiver(orders, queue, command, "east", instanceId, { ackInstanceId });
  return { restore, orders, queue, message, ackInstanceId, proof };
}

it("reads the committed receipt after the second exit without inserting or acknowledging again", async () => {
  const { restore, orders, queue, message, ackInstanceId } = await acknowledged();
  const { restored, recovery } = await restore();
  expect(restored).toEqual(message);
  expect(queue.checkpoint).toHaveBeenCalledWith(message.run);
  expect(recovery).toMatchObject({
    externalQueue: { pending: 1, acknowledged: 0 }, recoveryWrites: 0,
    afterAck: { instanceId: ackInstanceId, receiverExitCode: 88, externalQueue: { pending: 0, acknowledged: 1 } },
  });
  expect(orders.insert).toHaveBeenCalledTimes(1);
  expect(queue.acknowledge).toHaveBeenCalledTimes(1);
});

it("rejects missing or crossed acknowledgement evidence and a changed order or queue", async () => {
  const { restore, orders, queue, proof } = await acknowledged();
  for (const bad of [null, { ...proof, instanceId: randomUUID() }, { ...proof, runId: randomUUID() },
    { ...proof, previousInstanceId: randomUUID() }, { ...proof, recoveryWrites: 1 }]) {
    queue.checkpoint.mockResolvedValueOnce(bad);
    await expect(restore()).rejects.toThrow("acknowledgement checkpoint");
  }
  for (const bad of [{ cancelled: true }, { rows: 0 }, { receiptId: randomUUID() }]) {
    orders.read.mockResolvedValueOnce({ ...proof.database, ...bad });
    await expect(restore()).rejects.toThrow("Stored order");
  }
  const empty = await queue.read();
  for (const bad of [{ pending: 1 }, { enqueued: 2 }, { acknowledged: 0 }, { acknowledged: 2 }, { retryWrites: 0 }]) {
    queue.read.mockResolvedValueOnce({ ...empty, ...bad });
    await expect(restore()).rejects.toThrow("empty queue");
  }
  expect(orders.insert).toHaveBeenCalledTimes(1);
  expect(queue.acknowledge).toHaveBeenCalledTimes(1);
});

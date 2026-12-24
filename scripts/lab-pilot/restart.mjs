import { fork } from "node:child_process";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { delivery, redisQueue } from "./delivery.mjs";
import { receiver } from "./receiver.mjs";
import { checkOrder, readInterruption, resumePending } from "./recovery.mjs";

const interrupted = 87;
const afterAck = 88;
const key = (id) => `lab:restart:${id}`;

async function restoreAcknowledged(orders, queue, message, previousInstanceId, ackInstanceId) {
  const { run, orderId, receiptId } = message;
  const [saved, database, externalQueue] = await Promise.all([
    queue.checkpoint(run), orders.read(run), queue.read(run),
  ]);
  if (!saved || saved.runId !== run || saved.previousInstanceId !== previousInstanceId
    || saved.instanceId !== ackInstanceId || saved.recoveryWrites !== 0) {
    throw new Error("Missing or crossed acknowledgement checkpoint");
  }
  checkOrder(saved.database, orderId, receiptId);
  checkOrder(database, orderId, receiptId);
  if (saved.externalQueue.pending !== 1 || saved.externalQueue.enqueued !== 1 || saved.externalQueue.acknowledged !== 0
    || externalQueue.pending !== 0 || externalQueue.enqueued !== 1 || externalQueue.acknowledged !== 1
    || externalQueue.retryWrites !== null || externalQueue.retryAfterMs !== null) {
    throw new Error("Expected one acknowledged delivery and an empty queue");
  }
  return {
    restored: { run, orderId: database.orderId, receiptId: database.receiptId },
    recovery: {
      ...saved, afterAck: { instanceId: ackInstanceId, receiverExitCode: afterAck, database, externalQueue },
    },
  };
}

export async function restoreReceiver(orders, queue, command, environment, previousInstanceId, { checkpointId, ackInstanceId } = {}) {
  const marker = JSON.parse(await command("GET", key(previousInstanceId)));
  if (!marker || marker.environment !== environment || marker.instanceId !== previousInstanceId) {
    throw new Error("Missing or crossed receiver checkpoint");
  }
  const { run, item } = marker;
  const restored = JSON.parse(item);
  if (restored.run !== run) throw new Error("Receiver checkpoint belongs to another run");
  if (ackInstanceId) return restoreAcknowledged(orders, queue, restored, previousInstanceId, ackInstanceId);
  const gap = await readInterruption(orders, queue, run, item);
  const recovery = { stage: "receiver-restored", previousInstanceId, runId: run, receiverExitCode: interrupted, ...gap };
  const checkpoint = checkpointId ? { ...recovery, instanceId: checkpointId } : undefined;
  const recoveryWrites = await resumePending(orders, queue, run, item, checkpoint);
  return { restored, recovery: { ...recovery, recoveryWrites } };
}

export async function restartReceiver(orders, command) {
  if (!process.send) throw new Error("Expected a dedicated Lab receiver");
  const [{ environment, previousInstanceId, port, restartAfterAck, ackInstanceId }] = await once(process, "message");
  const instanceId = randomUUID();
  const queue = redisQueue(command);
  const interruptStatus = restartAfterAck && previousInstanceId && !ackInstanceId;
  const { restored, recovery } = previousInstanceId
    ? await restoreReceiver(orders, queue, command, environment, previousInstanceId, {
      checkpointId: interruptStatus ? instanceId : undefined, ackInstanceId,
    })
    : { recovery: { stage: "receiver-armed", restartAfterAck: restartAfterAck || undefined } };
  const audit = delivery(orders, queue, 4500, 3500, async (_, queue, run, item) => {
    const marker = JSON.stringify({ environment, instanceId, run, item });
    if (await command("SET", key(instanceId), marker, "NX") !== "OK" || await queue.head(run) !== item) {
      throw new Error("Expected a fresh receiver with one pending order");
    }
    const { orderId, receiptId } = JSON.parse(item);
    if (await orders.insert(run, orderId, receiptId) !== 1) throw new Error("Expected a new order");
    process.exit(interrupted);
  });
  const server = await receiver(audit.deliver, environment, async (run) => ({
    ...await audit.read(run), recovery: { ...recovery, instanceId },
  }), { port, restored, beforeStatus: interruptStatus ? () => process.exit(afterAck) : undefined });
  process.once("disconnect", () => server.close());
  process.send({ routes: server.routes, port: server.port, instanceId });
}

export async function superviseRestart(file, environment, { restartAfterAck = false } = {}) {
  let child, closing = false;
  function start(options) {
    child = fork(file, [], { execArgv: [] });
    return new Promise((resolve, reject) => {
      child.once("error", reject);
      child.once("exit", () => reject(new Error("Receiver exited before listening")));
      child.once("message", resolve);
      child.send({ environment, restartAfterAck, ...options });
    });
  }
  const { routes, port, instanceId } = await start();
  async function replace(expected, ackInstanceId) {
    const [code] = await once(child, "exit");
    if (closing) return;
    if (code !== expected) throw new Error("Unexpected receiver exit");
    return start({ port, previousInstanceId: instanceId, ackInstanceId });
  }
  const restarted = replace(interrupted).then((next) =>
    next && restartAfterAck ? replace(afterAck, next.instanceId) : next);
  return {
    routes, restarted,
    close() {
      closing = true;
      if (child.connected) child.disconnect();
    },
  };
}

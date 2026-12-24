import { fork } from "node:child_process";
import { once } from "node:events";

const interrupted = 86;

export function checkOrder(row, orderId, receiptId) {
  if (row.rows !== 1 || row.cancelled !== false || row.orderId !== orderId || row.receiptId !== receiptId) {
    throw new Error("Stored order does not match the pending delivery");
  }
}

async function pending(queue, run, item) {
  const head = await queue.head(run);
  if (!head || head !== item) throw new Error("Missing or changed pending delivery");
  const message = JSON.parse(head);
  if (message.run !== run) throw new Error("Pending delivery belongs to another run");
  return message;
}

export async function resumePending(orders, queue, run, item, checkpoint) {
  const { orderId, receiptId } = await pending(queue, run, item);
  checkOrder(await orders.read(run), orderId, receiptId);
  const writes = await orders.insert(run, orderId, receiptId);
  if (writes !== 0) throw new Error("Recovery created a new order");
  checkOrder(await orders.read(run), orderId, receiptId);
  await queue.acknowledge(run, item, writes, undefined, checkpoint);
  return writes;
}

export async function recoveryWorker(orders, queue) {
  if (!process.send) throw new Error("Expected a dedicated Lab worker");
  const [{ run, item, resume }] = await once(process, "message");
  if (!resume) {
    const { orderId, receiptId } = await pending(queue, run, item);
    const writes = await orders.insert(run, orderId, receiptId);
    if (writes !== 1) throw new Error("Expected a fresh order before interruption");
    process.exit(interrupted);
  }
  const writes = await resumePending(orders, queue, run, item);
  process.send({ writes });
  process.disconnect();
}

async function worker(file, run, item, resume) {
  const child = fork(file, [], { execArgv: [], timeout: 5000 });
  const exited = once(child, "close");
  let result;
  child.once("message", (message) => { result = message; });
  child.send({ run, item, resume });
  const [code] = await exited;
  if (code !== (resume ? 0 : interrupted) || (resume && result?.writes !== 0)) {
    throw new Error("Unexpected delivery worker outcome");
  }
  return { code, writes: result?.writes };
}

export async function readInterruption(orders, queue, run, item) {
  const [database, externalQueue, message] = await Promise.all([
    orders.read(run), queue.read(run), pending(queue, run, item),
  ]);
  checkOrder(database, message.orderId, message.receiptId);
  if (externalQueue.pending !== 1 || externalQueue.enqueued !== 1 || externalQueue.acknowledged !== 0) {
    throw new Error("Expected one unacknowledged message after interruption");
  }
  return { database, externalQueue };
}

export function interruptAfterCommit(file) {
  return async (orders, queue, run, item) => {
    const { code } = await worker(file, run, item, false);
    const { database, externalQueue } = await readInterruption(orders, queue, run, item);
    const { writes } = await worker(file, run, item, true);
    return { stage: "recovered", runId: run, workerExitCode: code, database, externalQueue, recoveryWrites: writes };
  };
}

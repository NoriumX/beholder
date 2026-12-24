import { setTimeout as delay } from "node:timers/promises";

export function redisQueue(command) {
  const run = (id, script, ...args) => command("EVAL", script, "2", `lab:{${id}}:pending`, `lab:{${id}}:stats`, ...args);
  return {
    async enqueue(id, item) {
      const length = await run(id, `
        redis.call('HINCRBY', KEYS[2], 'enqueued', 1)
        return redis.call('RPUSH', KEYS[1], ARGV[1])
      `, item);
      if (length !== 1) throw new Error("Unexpected pending delivery");
    },
    async head(id) {
      return command("LINDEX", `lab:{${id}}:pending`, "0");
    },
    async checkpoint(id) {
      return JSON.parse(await command("HGET", `lab:{${id}}:stats`, "recovery"));
    },
    async acknowledge(id, item, writes, retryAfterMs, checkpoint) {
      const removed = await run(id, `
        if redis.call('LINDEX', KEYS[1], 0) ~= ARGV[1] then return 0 end
        if ARGV[4] ~= '' then
          if redis.call('LLEN', KEYS[1]) ~= 1 or redis.call('HGET', KEYS[2], 'enqueued') ~= '1'
            or redis.call('HEXISTS', KEYS[2], 'acknowledged') == 1
            or redis.call('HSETNX', KEYS[2], 'recovery', ARGV[4]) ~= 1 then return 0 end
        end
        redis.call('LPOP', KEYS[1])
        redis.call('HINCRBY', KEYS[2], 'acknowledged', 1)
        if ARGV[3] ~= '' then
          redis.call('HSET', KEYS[2], 'retryWrites', ARGV[2], 'retryAfterMs', ARGV[3])
        end
        return 1
      `, item, String(writes), String(retryAfterMs ?? ""), checkpoint ? JSON.stringify({ ...checkpoint, recoveryWrites: writes }) : "");
      if (removed !== 1) throw new Error("Delivery changed before acknowledgement");
    },
    async read(id) {
      const [pending, enqueued, acknowledged, retryWrites, retryAfterMs] = await run(id, `
        return {redis.call('LLEN', KEYS[1]), redis.call('HGET', KEYS[2], 'enqueued'),
          redis.call('HGET', KEYS[2], 'acknowledged'), redis.call('HGET', KEYS[2], 'retryWrites'),
          redis.call('HGET', KEYS[2], 'retryAfterMs')}
      `);
      return { pending, enqueued: Number(enqueued), acknowledged: Number(acknowledged),
        retryWrites: retryWrites === null ? null : Number(retryWrites),
        retryAfterMs: retryAfterMs === null ? null : Number(retryAfterMs) };
    },
  };
}

export function delivery(orders, queue, holdMs = 8000, retryMs = 3500, recover) {
  const failures = new Set();
  const recoveries = new Map();
  async function consume(run, item, cancelled, retryAfterMs) {
    const head = await queue.head(run);
    if (head !== item) throw new Error("Unexpected delivery at queue head");
    const { orderId, receiptId } = JSON.parse(head);
    if (cancelled) await orders.cancel(run);
    const writes = cancelled ? 0 : await orders.insert(run, orderId, receiptId);
    if (writes !== Number(!cancelled && retryAfterMs === undefined)) throw new Error("Unexpected order write count");
    await queue.acknowledge(run, item, writes, retryAfterMs);
  }
  return {
    async deliver(signal, run, { orderId, receiptId, commit }) {
      const item = JSON.stringify({ run, orderId, receiptId });
      await queue.enqueue(run, item);
      try {
        await delay(holdMs, undefined, { signal });
      } catch (error) {
        if (!signal.aborted) throw error;
      }
      if (!signal.aborted) commit();
      if (recover && !signal.aborted) {
        recoveries.set(run, await recover(orders, queue, run, item));
      } else {
        await consume(run, item, signal.aborted);
      }
      const start = performance.now();
      delay(retryMs).then(async () => {
        await queue.enqueue(run, item);
        await consume(run, item, false, Math.round(performance.now() - start));
      }).catch(() => failures.add(run));
    },
    async read(run) {
      if (failures.has(run)) throw new Error("Redelivery failed");
      const [database, externalQueue] = await Promise.all([orders.read(run), queue.read(run)]);
      const evidence = { database, externalQueue };
      if (recover) evidence.recovery = recoveries.get(run) ?? { stage: "armed" };
      return evidence;
    },
  };
}

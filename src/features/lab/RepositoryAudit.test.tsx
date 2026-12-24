import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { RetryPath } from "./RepositoryAudit";
import { retryModel } from "./repositoryModel";

it("keeps each send, commit and reply in order on one card per attempt", () => {
  const view = (strategy: "per-id" | "per-request") => renderToStaticMarkup(
    <RetryPath lines={{ client: 2, service: 8 }} path={retryModel(strategy, 3)[3]} />,
  );
  const duplicate = view("per-request");
  expect(duplicate.match(/data-node=/g)).toHaveLength(4);
  expect(duplicate).toMatch(/Client L2.*Send order.*Commit row.*L8.*Lose response.*Attempt 4.*Retry same ID.*Receive result.*4 rows/);
  expect(view("per-id")).toMatch(/Attempt 4.*Reuse result.*1 row/);
});

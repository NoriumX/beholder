# Lab

Open **Lab** and choose a [Lab folder](../config/index.md#test-lab). A new folder opens **Overview**. Choose **Set up Lab** to prepare a local environment, then **Create test** to record your first steps. A folder with saved tests or suites and no action catalog opens **Test suites**.

For Android regression work, start in **Requirements**, link clean cases and use **Generate scenarios** to review variations. **Test runs** schedules approved cases. **Overview** shows the latest evidence for each requirement, clean case and deliberate fault. **Coverage** excludes deliberate faults. Check **Defects** for failures and quarantine, or **Reports** to compare campaigns and export anonymous measurements. See [Run an Android regression plan](./lab-verification.md#run-an-android-regression-plan).

Edit local profiles and environments in **Devices**. **Settings** opens the project folder and setup controls. Use **Library** for individual tests, recordings and catalog tools.

## Run suites

Choose **Test suites** and build a run from three parts.

> Test **Checkout** on **Shop QA** as **Preseller MX**

| Part | What it is |
| --- | --- |
| **Test** | One or more suites. A suite is a list of tests |
| **on** | One or more environments: the app version and who answers it |
| **as** | One or more profiles: who uses the app and on which emulator |

Press a part to change it, then press **Run**. Choose the [Lab folder](../config/index.md#test-lab) first. If a part has nothing to choose, Lab tells you what is missing.

Lab runs every test once for each environment and profile you picked. Two environments and two profiles run each test four times. Up to four emulators work at the same time and the rest wait for their turn.

For paired clean installs and CI, see [Verify a release in Lab](./lab-verification.md).

## Create an environment

In **Devices**, choose **New environment**. Select an existing environment to edit it. Renaming it preserves saved combinations and past results.

- In **Request handling**, choose a group of [mocks](./mocks.md), a [local service](./routes.md) or both. Mocks answer first, then the local service. **Local only** blocks unmatched proxy requests. With it off, unmatched requests can reach the real server. If a selected group or service is missing, Lab names it and stops before the run.
- **Block real orders** starts turned on. Lab refuses the requests that change data on the server and shows which ones under the switch. It copies the rules of the environment you started from. If none of them covers orders, it adds `PUT`, `PATCH`, `DELETE` and every `POST` with `order` in its path. Check that this covers your app: an order sent to another path is not blocked. **More settings** shows the full list. Your mocks and your local service still answer orders, because those never leave your computer

## Create a profile

In **Devices**, choose **New profile**. Give it a role, a country and the emulator it runs on. Two profiles with their own emulators run at the same time. Two profiles on the same emulator take turns.

## Save a combination

**Save** keeps the tests, environments and profiles you picked under a name, such as Before a release. Choose the name later to pick them all again. If something in it was deleted, the menu says **incomplete** and Lab tells you what is missing.

## See the results

**List** has one row per test and one column per environment and profile. **Failed** also includes tests that could not start. Press a row to see:

- **Should show** and **Showed**: the same step in a run that passed and in this one. Without an earlier pass, it shows what the test expected
- **Why** it failed, in one line
- The last request that failed before that. It may not be the cause
- Every screen the test went through

A result belongs to its environment and profile. When you change the test, the environment or the profile, the old result shows as changed until you run it again.

## Watch the devices

**Canvas** shows the emulators live, up to four. Each one has the test it is running, the screens it already went through and the last request that failed. The devices of your profiles appear on their own. **Add device** shows another one.

- Drag the background to move and use the wheel to zoom
- **Focus** shows one device with its recent requests. Press Escape to go back
- Press a device that finished to open its result
- **Live video** replaces the pictures with video. See [how it works](./emulators.md#compare-screens-in-lab)

The canvas only watches. Closing a device there does not stop its test. **Stop** at the top stops the whole run.

## Everything else

The **Library** button opens a separate view with the suites, single tests, variants, coverage and the [action catalog](./lab-catalog.md). Its suites and tests show the last result in the environment under **Run in**, with any profile. While Lab runs a line of tests, Library cannot start another one. **Stop all** ends the whole line from there.

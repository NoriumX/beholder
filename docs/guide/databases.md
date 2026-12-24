# Databases

Choose a device tab, an installed app and a SQLite file. Beholder reads a local snapshot. The sidebar lists tables, their row counts and their columns. Search by table or column name, press Enter to open the first match, or use the controls to hide empty tables and sort by size.

## Build a query

The SQL editor opens by default above the results. Write a query or click a table to generate a SELECT query and see its first 100 rows. Search and filters apply to the whole table before pagination.

- Use **Columns** to select fields. Choose **Only** beside a column to start with one field, or **Show all** to restore all fields.
- Right-click a cell and choose **Filter by this value** or **Exclude this value**. Use **Filters** to add comparisons. Conditions combine with AND.
- Type in **Search all rows** and press Enter. Search checks all columns, including hidden ones. Percent signs and underscores are literal characters.
- Click a column heading to sort ascending, descending, then clear the sort. Click a row to inspect or copy its fields.
- Select text and press Cmd+Enter or Ctrl+Enter to run just that selection. With no selection, **Run** uses the whole tab. **Hide SQL** makes room for more rows. **Show SQL** restores the editor with your query, filters and order intact.

The visual controls build queries for one table. A custom query stays in its own tab. Its results are read-only. To edit cells, return to the table in the sidebar. The browser demo uses sample data and shows generated SQL. Device access and custom SQL require the desktop app.

## Edit and apply changes

Choose **Edit**. Double-click a cell and press Enter to save or Escape to cancel. Alternatively, use the pencil by a row, then the pencil beside a field. Check the previous value, choose **Text**, **Number** or **NULL**, then **Save to snapshot**. An empty string is different from SQL NULL. Binary fields and rows without a safe SQLite row identifier stay read-only in the grid.

In edit mode you can also run an INSERT, UPDATE or DELETE statement on the snapshot. Beholder records which rows actually changed. Schema experiments such as CREATE, ALTER and DROP stay local. Apply or revert row changes before a schema experiment. Revert to restore the device schema before making live edits again.

**Review** lists pending statements. Choose **Apply changes**, verify the device, app package and database name, then confirm. Beholder applies row changes inside a single SQLite transaction on that device. The app stays open and the database file stays in place. If the app caches data, refresh the relevant screen so it reads SQLite again.

Updates check the primary key and the previous values of the edited fields. For tables without a declared primary key, Beholder checks the row identifier and the original row. Deletes check the entire original row. Inserts must satisfy the database constraints. A conflicting edit, missing row, schema mismatch or additional writes caused by a trigger or cascade cancel the batch. Local edits remain available for review. **Revert** discards them and reloads device data.

With unapplied edits, the view stays on their device when you choose another tab, and a bar says which one it is. Apply or revert them to move on. If that device is no longer connected, you can only discard them.

Live editing requires the Android sqlite3 command and write access to the app database through run-as or the emulator's ADB permissions. If the connection drops before confirmation, refresh the snapshot to verify the result before trying again.

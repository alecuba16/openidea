/**
 * The Database wire's own types the tree helpers need, matching `bindings.ts`:
 * `db_explain`'s plan node (`DbPlanNode`), an operation with the object it
 * works on and the parent index it hangs under.
 */
export type DbPlanProperty = { name: string; value: string };

export type DbPlanNode = {
  parent: number | null;
  /** `Full Scan`, `Index Scan`, `Hash Join`… */
  operation: string;
  /** The object it works on and its key details (`table: o;`). */
  params: string;
  properties: DbPlanProperty[];
};

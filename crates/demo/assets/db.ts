import { createHash } from 'node:crypto';

import { Client } from 'pg';

import { rebuildPage } from './page';

export interface PgSettings {
  host: string;
  port: number;
  database: string;
  user: string;
  password: string;
  ssl?: boolean;
}

/** A table name comes from the user, so it is always quoted. */
export function quoteIdent(name: string): string {
  return `"${name.replace(/"/g, '""')}"`;
}

export function connectionKey(settings: PgSettings): string {
  const { host, port, database, user } = settings;
  return createHash('sha256').update([host, port, database, user].join('|')).digest('hex').slice(0, 12);
}

export async function connect(settings: PgSettings): Promise<Client> {
  const client = new Client({ ...settings, statement_timeout: 30_000 });
  await client.connect();
  return client;
}

export async function listTables(client: Client): Promise<string[]> {
  const res = await client.query<{ name: string }>(
    `SELECT table_name AS name
       FROM information_schema.tables
      WHERE table_schema = 'public'
      ORDER BY table_name`,
  );
  return res.rows.map((row) => row.name);
}

export interface Columns {
  id: string;
  text: string;
  vector: string;
}

export interface Part {
  pageId: string;
  text: string;
  metadata: Record<string, unknown>;
  distance: number;
}

export async function findColumns(client: Client, table: string): Promise<Columns> {
  const res = await client.query<{ column_name: string; udt_name: string }>(
    `SELECT column_name, udt_name
       FROM information_schema.columns
      WHERE table_name = $1`,
    [table],
  );
  const named = (type: string) => res.rows.find((row) => row.udt_name === type)?.column_name;
  return { id: 'id', text: named('text') ?? 'text', vector: named('vector') ?? 'embedding' };
}

export async function nearest(
  client: Client,
  table: string,
  vector: number[],
  limit: number,
): Promise<Part[]> {
  const res = await client.query<Part>(
    `SELECT metadata->>'page_id' AS "pageId",
            text,
            metadata,
            embedding <=> $1::vector AS distance
       FROM ${quoteIdent(table)}
      ORDER BY distance ASC
      LIMIT $2`,
    [JSON.stringify(vector), limit],
  );
  return res.rows;
}

export async function countParts(client: Client, table: string): Promise<number> {
  const res = await client.query<{ total: string }>(
    `SELECT count(*) AS total FROM ${quoteIdent(table)}`,
  );
  return Number(res.rows[0]?.total ?? 0);
}

/** False for an empty name, so a new node shows its form. */
export async function hasTable(client: Client, table: string): Promise<boolean> {
  if (!table) return false;
  const tables = await listTables(client);
  return tables.includes(table);
}

/** The model that wrote the vectors. A question must use the same one. */
export async function readModel(client: Client, table: string) {
  const res = await client.query<{ embedding_model: string }>(
    `SELECT embedding_model FROM _tables WHERE name = $1`,
    [table],
  );
  return res.rows[0]?.embedding_model ?? null;
}

// The whole text of each page, built again from its parts.
export async function fetchPagesText(
  client: Client,
  table: string,
  textCol: string,
  pageIds: string[],
): Promise<Map<string, string>> {
  const out = new Map<string, string>();
  if (pageIds.length === 0) return out;
  const res = await client.query<{ page_id: string; content: string }>(
    `SELECT metadata->>'page_id' AS page_id,
            ${quoteIdent(textCol)} AS content
       FROM ${quoteIdent(table)}
      WHERE metadata->>'page_id' = ANY($1)
      ORDER BY metadata->>'page_id',
               (metadata->>'part')::INTEGER ASC NULLS LAST`,
    [pageIds],
  );
  const parts = new Map<string, string[]>();
  for (const row of res.rows) {
    const known = parts.get(row.page_id) ?? [];
    known.push(row.content);
    parts.set(row.page_id, known);
  }
  for (const [id, texts] of parts) {
    out.set(id, rebuildPage(texts));
  }
  return out;
}

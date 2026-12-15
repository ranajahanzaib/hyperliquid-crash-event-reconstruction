export async function GET(request: Request, context: { params: Promise<{ resource: string }> }) {
  const { resource } = await context.params;
  if (!["manifest", "chunk"].includes(resource)) return Response.json({ error: "Invalid resource." }, { status: 400 });
  const upstream = new URL("/api/v1/replay/workspace/" + resource, process.env.CRASH_API_URL ?? "http://localhost:8080");
  if (resource === "chunk") {
    const from = new URL(request.url).searchParams.get("from_ms");
    if (!from || !/^\d+$/.test(from)) return Response.json({ error: "Invalid chunk boundary." }, { status: 400 });
    upstream.searchParams.set("from_ms", from);
  }
  try {
    const response = await fetch(upstream, { cache: "no-store", signal: request.signal });
    return new Response(response.body, { status: response.status, headers: { "Content-Type": "application/json" } });
  } catch {
    return Response.json({ error: "Replay data unavailable." }, { status: 503 });
  }
}

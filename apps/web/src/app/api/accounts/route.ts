const resources = new Set(["list", "detail", "activity"]);

export async function GET(request: Request) {
  const incoming = new URL(request.url);
  const resource = incoming.searchParams.get("resource") ?? "list";
  if (!resources.has(resource)) {
    return Response.json({ error: "Unknown account resource." }, { status: 400 });
  }

  const params = new URLSearchParams(incoming.searchParams);
  const address = params.get("address") ?? "";
  params.delete("resource");
  params.delete("address");
  const suffix = resource === "list" ? "" : `/${encodeURIComponent(address)}${resource === "activity" ? "/activity" : ""}`;
  const upstream = new URL(`/api/v1/accounts${suffix}?${params.toString()}`, process.env.CRASH_API_URL ?? "http://localhost:8080");

  try {
    const response = await fetch(upstream, { cache: "no-store" });
    return new Response(response.body, {
      status: response.status,
      headers: { "Content-Type": response.headers.get("Content-Type") ?? "application/json" },
    });
  } catch {
    return Response.json({ error: "The account API is unavailable." }, { status: 503 });
  }
}

import { Shell } from "../../components";
import { AccountDetail } from "./AccountDetail";

export default async function AccountPage({ params }: { params: Promise<{ address: string }> }) {
  const { address } = await params;
  return <Shell active="/accounts"><AccountDetail address={decodeURIComponent(address)} /></Shell>;
}

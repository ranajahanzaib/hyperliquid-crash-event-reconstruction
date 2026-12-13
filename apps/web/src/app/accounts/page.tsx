import { Shell } from "../components";
import { AccountsExplorer } from "./AccountsExplorer";

export default function Accounts() {
  return <Shell active="/accounts">
    <div className="page-heading"><div><div className="eyebrow">PARTICIPANTS <span>·</span> ACCOUNT-SIDE RECORDS</div><h1>Participant investigation</h1><p className="subtitle">Search and compare pseudonymous source addresses observed during the UTC event window</p></div></div>
    <AccountsExplorer />
  </Shell>;
}

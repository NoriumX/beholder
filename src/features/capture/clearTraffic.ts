import { invoke } from "../../lib/tauri";
import { useTraffic } from "../../store/traffic";

export function clearTraffic() {
  useTraffic.getState().clear();
  void invoke("metrics_clear").catch(() => {});
}

function advance(index, data) {
  if (index === 0) return {screen:"SignIn"};
  if (index === 1 && data.authenticated && data.synced) return {screen:"Home",item:data.item};
  if (index === 2 && data.quantity === 1) return {screen:"Summary",summary:"1 item"};
  if (index === 3 && Number.isFinite(data.total)) return {screen:"Preview",total:data.total.toFixed(2)};
  throw new Error("Unexpected preview state");
}
advance(0, {})

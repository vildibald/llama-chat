document.querySelector("button").addEventListener("click", () => {
  void window.__TAURI__.core.invoke("stop_control");
});

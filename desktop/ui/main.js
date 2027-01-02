// Asks for the server, and goes there.
const { invoke } = window.__TAURI__.core;
const find = (id) => document.getElementById(id);
const [form, address, problem, status] = ["form", "address", "problem", "status"].map(find);

async function go(command, input) {
  form.hidden = true;
  problem.hidden = true;
  status.hidden = false;
  try {
    const url = await invoke(command, input);
    if (url) {
      // Without a way back to this page.
      location.replace(url);
      return;
    }
  } catch (error) {
    problem.textContent = error.message;
    problem.hidden = false;
    address.value = error.address;
  }
  status.hidden = true;
  form.hidden = false;
  address.focus();
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  void go("choose_server", { address: address.value });
});

void go("server");

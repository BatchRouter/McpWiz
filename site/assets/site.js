const statusMessage = document.getElementById("copy-status");

if (navigator.clipboard?.writeText) {
  for (const button of document.querySelectorAll("button[data-copy]")) {
    const source = document.querySelector(`#${button.dataset.copy} code`);
    button.hidden = false;
    button.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(source.textContent);
        statusMessage.textContent = "Copied to clipboard.";
      } catch {
        const range = document.createRange();
        range.selectNodeContents(source);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        statusMessage.textContent = "Command selected. Use your keyboard to copy it.";
      }
    });
  }
}

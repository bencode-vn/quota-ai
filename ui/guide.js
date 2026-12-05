// Mở các liên kết ngoài (data-ext) bằng trình duyệt hệ thống thay vì điều hướng cửa sổ hướng dẫn.
const { invoke } = window.__TAURI__.core;
document.querySelectorAll("a[data-ext]").forEach((a) => {
  a.addEventListener("click", (e) => {
    e.preventDefault();
    invoke("open_external", { url: a.href });
  });
});

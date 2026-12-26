const video = document.querySelector(".hero-video");
const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

video.addEventListener("playing", () => video.classList.add("is-playing"));
video.addEventListener("error", () => video.classList.remove("is-playing"));

function syncMotion() {
  if (reducedMotion.matches) {
    video.pause();
    video.classList.remove("is-playing");
    video.removeAttribute("src");
    video.load();
  } else {
    if (!video.getAttribute("src")) video.src = video.dataset.src;
    video.play().catch(() => video.classList.remove("is-playing"));
  }
}

reducedMotion.addEventListener("change", syncMotion);
syncMotion();

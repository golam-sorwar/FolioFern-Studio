// A worker's timer keeps its pace while the window is hidden. The page's own timers and frames do not.
setInterval(() => postMessage(0), 33);

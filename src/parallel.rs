//! Tareas de CPU independientes. La lectura y la escritura conservan el orden.
//! La ventana de peticiones limita tanto el trabajo pendiente como la memoria.
use std::collections::VecDeque;
use std::io;
use std::sync::{Mutex, mpsc};
use std::thread;

pub(crate) fn threads(request: usize) -> io::Result<usize> {
    match request {
        0 => Ok(thread::available_parallelism()
            .map_or(1, usize::from)
            .min(32)),
        1..=32 => Ok(request),
        _ => Err(crate::invalid(
            "Usa entre 1 y 32 hilos o 0 para selección automática",
        )),
    }
}

type Job<T, U> = (T, mpsc::SyncSender<io::Result<U>>);

pub(crate) fn ordered<T: Send, U: Send>(
    count: u64,
    workers: usize,
    mut get: impl FnMut(u64) -> io::Result<T>,
    work: impl Fn(T) -> io::Result<U> + Sync,
    mut put: impl FnMut(U) -> io::Result<()>,
) -> io::Result<()> {
    let workers = count.min(workers as u64) as usize;
    if workers <= 1 {
        for i in 0..count {
            put(work(get(i)?)?)?;
        }
        return Ok(());
    }
    let (send, recv) = mpsc::channel::<Job<T, U>>();
    let recv = Mutex::new(recv);
    let task = &work;
    let queue = &recv;
    thread::scope(move |scope| {
        for _ in 0..workers {
            thread::Builder::new().spawn_scoped(scope, move || {
                loop {
                    let job = queue.lock().unwrap().recv();
                    let Ok((input, output)) = job else { break };
                    if output.send(task(input)).is_err() {
                        break;
                    }
                }
            })?;
        }
        let cancelled = || io::Error::other("Se interrumpió una tarea de compresión o extracción");
        let mut pending = VecDeque::new();
        for index in 0..count {
            let (answer, result) = mpsc::sync_channel(1);
            send.send((get(index)?, answer)).map_err(|_| cancelled())?;
            pending.push_back(result);
            if pending.len() == 2 * workers {
                put(pending
                    .pop_front()
                    .unwrap()
                    .recv()
                    .map_err(|_| cancelled())??)?;
            }
        }
        drop(send);
        for result in pending {
            put(result.recv().map_err(|_| cancelled())??)?;
        }
        Ok(())
    })
}

#[test]
fn preserves_order_and_stops_on_error() {
    let mut v = vec![];
    ordered(
        100,
        4,
        Ok,
        |n| Ok(n * 2),
        |n| {
            v.push(n);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(v, (0..100).map(|n| n * 2).collect::<Vec<_>>());
    assert!(
        ordered(
            20,
            3,
            Ok,
            |n| if n == 3 {
                Err(crate::invalid("prueba"))
            } else {
                Ok(n)
            },
            |_| Ok(())
        )
        .is_err()
    );
}

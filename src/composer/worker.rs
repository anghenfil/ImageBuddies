use std::collections::VecDeque;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use rocket::tokio;
use rocket::tokio::sync::mpsc;
use crate::composer::{ComposeJob, ComposeMode, QueuedImage};

pub struct Worker{
    job_sender: mpsc::Sender<ComposeJob>,
    image_sender: mpsc::Sender<QueuedImage>
}

pub const IMAGES_TO_BLEND: usize = 3;
pub const COMPOSE_MODE : ComposeMode = ComposeMode::Average;
pub const REQUIRED_SIMILARITY : u8 = 80;
/// How often queued images are re-matched when no new images arrive
pub const REMATCH_INTERVAL : Duration = Duration::from_secs(10);

impl Worker{
    pub fn start() -> Worker{
        let (image_sender, image_receiver) = mpsc::channel(100);
        let (job_sender, job_receiver) = mpsc::channel(100);

        Self::start_image_matcher(job_sender.clone(), image_receiver);
        Self::start_composer(job_receiver);

        Worker{
            job_sender,
            image_sender
        }
    }

    fn start_image_matcher(job_sender: mpsc::Sender<ComposeJob>, mut image_receiver: mpsc::Receiver<QueuedImage>){
        tokio::task::spawn(async move{
            let mut image_queue : VecDeque<crate::composer::QueuedImage > = VecDeque::new();
            // Similarity grows with waiting time, so queued images may match later even without new uploads
            let mut rematch_interval = tokio::time::interval(REMATCH_INTERVAL);
            rematch_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

            loop{
                tokio::select! {
                    received = image_receiver.recv() => match received{
                        None => {
                            debug!("image_receiver mpsc channel dropped. Stopping image_matcher");
                            break;
                        }
                        Some(image) => {
                            image_queue.push_back(image);
                        }
                    },
                    _ = rematch_interval.tick() => {}
                }
                if image_queue.len() >= IMAGES_TO_BLEND{
                    // Search x matching images and remove them from the queue
                    Self::match_images(&mut image_queue, &job_sender).await;
                }
            }
        });
    }

    async fn match_images(image_queue: &mut VecDeque<QueuedImage>, job_sender: &mpsc::Sender<ComposeJob>){
        if image_queue.len() < IMAGES_TO_BLEND{
            return;
        }
        let base_image = image_queue.get(0).unwrap();

        let mut candidates: Vec<usize> = Vec::new();
        let mut i = 1;

        while candidates.len() < IMAGES_TO_BLEND-1 {
            match image_queue.get(i){
                None => break,
                Some(other_image) => {
                    let similarity = base_image.calc_similarity(other_image);
                    if similarity >= REQUIRED_SIMILARITY{
                        candidates.push(i);
                    }
                    i = i+1
                }
            }
        }

        // Check if we found enough images
        if candidates.len() == IMAGES_TO_BLEND-1{
            let mut buddies = Vec::new();
            buddies.push(image_queue.pop_front().unwrap());

            // Every removal (pop_front + previous candidates) shifts the remaining indices one to the left
            for (removed, candidate) in candidates.into_iter().enumerate(){
                buddies.push(image_queue.remove(candidate - 1 - removed).unwrap());
            }

            job_sender.send(ComposeJob {
                images: buddies,
                mode: COMPOSE_MODE,
            }).await.expect("Couldn't send job to composer!");
        }
    }

    fn start_composer(mut job_receiver: mpsc::Receiver<ComposeJob>){

    }
}


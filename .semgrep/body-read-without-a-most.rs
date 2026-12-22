// How a vendor's answer may be read, and how it may not (body-read-without-a-most.yml).

fn text(mut answer: Response<Body>) -> String {
    // ruleid: body-read-without-a-most
    answer.body_mut().read_to_string().unwrap_or_default()
}

fn bytes(mut answer: Response<Body>) -> Result<Vec<u8>, Error> {
    // ruleid: body-read-without-a-most
    answer.body_mut().read_to_vec()
}

fn json(mut answer: Response<Body>) -> Result<Page, Error> {
    // ruleid: body-read-without-a-most
    let page = answer.body_mut().read_json::<Page>()?;
    Ok(page)
}

fn json_of_a_known_type(mut answer: Response<Body>) -> Result<Page, Error> {
    // ruleid: body-read-without-a-most
    answer.body_mut().read_json()
}

// The S3 adapter's `get`, as it was: a team's bucket could answer without end.
fn endless_object(mut response: Response<Body>) -> Result<Vec<u8>, Error> {
    // ruleid: body-read-without-a-most
    let bytes = response.body_mut().with_config().limit(u64::MAX).read_to_vec();
    bytes
}

fn reader(mut answer: Response<Body>) -> Result<Vec<u8>, Error> {
    let mut held = Vec::new();
    // ruleid: body-read-without-a-most
    answer.body_mut().as_reader().read_to_end(&mut held)?;
    Ok(held)
}

fn download(mut answer: Response<Body>, file: &mut File) -> Result<u64, Error> {
    // ruleid: body-read-without-a-most
    std::io::copy(&mut answer.body_mut().as_reader(), file)
}

fn stream(answer: Response<Body>) -> Box<dyn Read> {
    // ruleid: body-read-without-a-most
    Box::new(answer.into_body().into_reader())
}

// `weft logs --whole`, as it was: past the most the log ended as if that were all of it.
fn stream_cut_in_silence(answer: Response<Body>) -> Box<dyn Read> {
    // ruleid: body-read-without-a-most
    Box::new(answer.into_body().into_reader().take(MOST_OF_A_SERVER))
}

async fn hyper(answer: Response<Incoming>) -> Result<Bytes, Error> {
    // ruleid: body-read-without-a-most
    let whole = answer.into_body().collect().await?;
    Ok(whole.to_bytes())
}

async fn axum(body: Body) -> Result<Bytes, Error> {
    // ruleid: body-read-without-a-most
    axum::body::to_bytes(body, usize::MAX).await
}

async fn axum_by_its_short_name(body: Body) -> Result<Bytes, Error> {
    // ruleid: body-read-without-a-most
    to_bytes(body, usize::MAX).await
}

fn text_with_a_most(mut answer: Response<Body>) -> Result<String, Unread> {
    // ok: body-read-without-a-most
    text_at_most(answer.body_mut().as_reader(), MOST_ANSWER)
}

fn bytes_with_a_most(mut answer: Response<Body>) -> Result<Vec<u8>, String> {
    // ok: body-read-without-a-most
    weft_ports::read_at_most(answer.body_mut().as_reader(), MOST).map_err(|e| e.to_string())
}

fn file_with_a_most(mut answer: Response<Body>, file: &mut File) -> Result<u64, Unread> {
    // ok: body-read-without-a-most
    copy_at_most(answer.body_mut().as_reader(), file, LARGEST_FILE)
}

fn stream_with_a_most(answer: Response<Body>) -> Box<dyn Read> {
    // ok: body-read-without-a-most
    Box::new(at_most(answer.into_body().into_reader(), MOST_OF_A_SERVER))
}

async fn hyper_with_a_most(answer: Response<Incoming>) -> Result<Bytes, Error> {
    // ok: body-read-without-a-most
    let whole = Limited::new(answer.into_body(), MOST_ANSWER).collect().await?;
    Ok(whole.to_bytes())
}

async fn axum_with_a_most(body: Body) -> Result<Bytes, Error> {
    // ok: body-read-without-a-most
    to_bytes(body, LONGEST_BODY).await
}

fn a_file_of_its_own(path: &Path) -> std::io::Result<String> {
    // ok: body-read-without-a-most
    std::fs::read_to_string(path)
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_test_reads_as_it_likes() {
        // ok: body-read-without-a-most
        let sent = axum::body::to_bytes(body, usize::MAX).await.unwrap();
    }
}

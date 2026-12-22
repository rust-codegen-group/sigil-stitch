use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::code_node::CodeNode;
use sigil_stitch::code_renderer::CodeRenderer;
use sigil_stitch::import::ImportGroup;
use sigil_stitch::lang::typescript::TypeScript;
use sigil_stitch::prelude::{CallableParam, CallableParamPresence, FileSpec, TypeArgument};
use sigil_stitch::type_name::TypeName;

fn structural_type(index: usize) -> TypeName {
    TypeName::application(
        TypeName::primitive(&format!("Container{index}")),
        vec![
            TypeArgument::Single(TypeName::array(TypeName::primitive(&format!(
                "Value{index}"
            )))),
            TypeArgument::Single(TypeName::optional(TypeName::primitive(&format!(
                "Error{index}"
            )))),
        ],
    )
}

fn imported_type(index: usize, callable: bool) -> TypeName {
    let base = TypeName::importable(&format!("./models{}", index % 8), "Container");
    let module = format!("./values{}", index % 8);
    let value = if index % 16 < 8 {
        TypeName::importable_type(&module, "Value")
    } else {
        TypeName::importable(&module, "Value")
    };
    let application = TypeName::application(
        base,
        vec![
            TypeArgument::Single(value.clone()),
            TypeArgument::Single(TypeName::optional(value.clone())),
        ],
    );
    if !callable {
        return application;
    }
    TypeName::callable(
        vec![CallableParam::Single {
            name: None,
            type_name: application,
            presence: CallableParamPresence::Required,
        }],
        vec![value],
    )
}

fn imported_block(size: usize, callable: bool) -> CodeBlock {
    let mut builder = CodeBlock::builder();
    for index in 0..size {
        builder.add(
            "type Local%L = %T;\n",
            (index.to_string(), imported_type(index, callable)),
        );
    }
    builder.build().unwrap()
}

fn wide_block(type_count: usize) -> CodeBlock {
    let mut block = CodeBlock::builder();
    for index in 0..type_count {
        if index > 0 {
            block.add("; ", ());
        }
        block.add("%T", structural_type(index));
    }
    block.build().unwrap()
}

fn nested_chunk(start: usize, type_count: usize, depth: usize) -> CodeBlock {
    if depth == 0 {
        let mut block = CodeBlock::of("", ()).unwrap();
        let mut sequence = Vec::with_capacity(type_count.saturating_mul(2));
        for index in start..start + type_count {
            if index > start {
                sequence.push(CodeNode::Literal("; ".to_string()));
            }
            sequence.push(CodeNode::TypeRef(structural_type(index)));
        }
        // Preserve the measured Sequence grouping; the public builder has no
        // Sequence constructor, so this fixture uses the released escape hatch.
        block.nodes_mut().push(CodeNode::Sequence(sequence));
        return block;
    }

    CodeBlock::of("%L", nested_chunk(start, type_count, depth - 1)).unwrap()
}

fn nested_block(type_count: usize) -> CodeBlock {
    const CHUNK_SIZE: usize = 16;
    let mut block = CodeBlock::builder();
    for start in (0..type_count).step_by(CHUNK_SIZE) {
        let chunk_size = CHUNK_SIZE.min(type_count - start);
        block.add_code(nested_chunk(start, chunk_size, 3));
    }
    block.build().unwrap()
}

fn render(block: &CodeBlock) {
    let language = TypeScript::new();
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&language, &imports, usize::MAX);
    black_box(renderer.render(black_box(block)).unwrap());
}

fn benchmark_type_name_lowering(criterion: &mut Criterion) {
    const SIZES: [usize; 3] = [128, 256, 512];

    let mut wide = criterion.benchmark_group("type_name_lowering_wide");
    for size in SIZES {
        let input = wide_block(size);
        wide.throughput(Throughput::Elements(size as u64));
        wide.bench_with_input(
            BenchmarkId::from_parameter(size),
            &input,
            |bencher, block| {
                bencher.iter(|| render(block));
            },
        );
    }
    wide.finish();

    let mut nested = criterion.benchmark_group("type_name_lowering_nested");
    for size in SIZES {
        let input = nested_block(size);
        nested.throughput(Throughput::Elements(size as u64));
        nested.bench_with_input(
            BenchmarkId::from_parameter(size),
            &input,
            |bencher, block| {
                bencher.iter(|| render(block));
            },
        );
    }
    nested.finish();

    for callable in [false, true] {
        let shape = if callable { "callable" } else { "application" };
        for operation in ["direct", "file_imports"] {
            let mut group = criterion.benchmark_group(format!("{operation}_{shape}"));
            for size in SIZES {
                let block = imported_block(size, callable);
                group.throughput(Throughput::Elements(size as u64));
                if operation == "direct" {
                    group.bench_with_input(
                        BenchmarkId::from_parameter(size),
                        &block,
                        |bencher, block| {
                            bencher.iter(|| render(block));
                        },
                    );
                } else {
                    let file = FileSpec::builder("types.ts")
                        .add_code(block)
                        .build()
                        .unwrap();
                    group.bench_with_input(
                        BenchmarkId::from_parameter(size),
                        &file,
                        |bencher, file| {
                            bencher.iter(|| black_box(file.render(usize::MAX).unwrap()));
                        },
                    );
                }
            }
            group.finish();
        }
    }
}

criterion_group!(benches, benchmark_type_name_lowering);
criterion_main!(benches);
